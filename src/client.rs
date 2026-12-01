use std::fmt;
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures_util::lock::Mutex;
use reqwest::header::{ACCEPT, AUTHORIZATION, HeaderValue};
use reqwest::{StatusCode, Url};
use serde::de::DeserializeOwned;

use crate::error::{Error, Result};

/// The environment variable read by [`Client::from_env`].
pub const API_KEY_ENV_VAR: &str = "GARMIN_PERSONAL_API_KEY";

const DEFAULT_BASE_URL: &str = "https://personal.connectapi.garmin.com";
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);
const DEFAULT_USER_AGENT: &str = concat!("garmin-rs/", env!("CARGO_PKG_VERSION"));
const TOKEN_PATH: &str = "/personalapitoken-service/personal-api/personal-api-key/token";
/// Access tokens are valid for 24 hours; refresh an hour early to absorb clock skew.
const TOKEN_REFRESH_AFTER: Duration = Duration::from_secs(23 * 60 * 60);

/// An asynchronous client for the Garmin Connect Personal API.
///
/// The client exchanges your personal API key for a short-lived access token on
/// the first request, caches the token, and refreshes it automatically before it
/// expires (or when Garmin rejects it). You never handle access tokens yourself.
///
/// `Client` is cheap to clone: clones share the same connection pool and cached
/// access token. Concurrent requests share a token exchange when the cache is
/// empty or needs refreshing.
///
/// # Examples
///
/// ```no_run
/// # async fn example() -> garmin_rs::Result<()> {
/// use garmin_rs::Client;
///
/// let client = Client::new("your-personal-api-key");
/// let settings = client.user_settings().await?;
/// println!("Hello, {}!", settings.display_name.unwrap_or_default());
/// # Ok(())
/// # }
/// ```
#[derive(Clone)]
pub struct Client {
    inner: Arc<Inner>,
}

struct Inner {
    http: reqwest::Client,
    base_url: String,
    api_key: String,
    token: Mutex<Option<Arc<AccessToken>>>,
}

struct AccessToken {
    value: String,
    refresh_at: Instant,
}

impl Client {
    /// Creates a client with default settings.
    ///
    /// Use [`Client::builder`] to configure the timeout, user agent, or base URL.
    ///
    /// # Panics
    ///
    /// Panics if the TLS backend cannot be initialized, mirroring
    /// `reqwest::Client::new`. Use [`Client::builder`] to handle this as an error
    /// instead.
    ///
    /// # Examples
    ///
    /// ```
    /// let client = garmin_rs::Client::new("your-personal-api-key");
    /// ```
    pub fn new(api_key: impl Into<String>) -> Self {
        Self::builder(api_key)
            .build()
            .expect("failed to initialize the HTTP client")
    }

    /// Creates a client using the API key in the `GARMIN_PERSONAL_API_KEY`
    /// environment variable.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Config`] if the variable is unset, empty, or not valid
    /// Unicode, or if the HTTP client cannot be initialized.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # fn example() -> garmin_rs::Result<()> {
    /// let client = garmin_rs::Client::from_env()?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn from_env() -> Result<Self> {
        match std::env::var(API_KEY_ENV_VAR) {
            Ok(key) if !key.trim().is_empty() => Self::builder(key).build(),
            _ => Err(Error::Config(format!(
                "the {API_KEY_ENV_VAR} environment variable is not set"
            ))),
        }
    }

    /// Returns a [`ClientBuilder`] for configuring a client.
    ///
    /// # Examples
    ///
    /// ```
    /// use std::time::Duration;
    ///
    /// # fn example() -> garmin_rs::Result<()> {
    /// let client = garmin_rs::Client::builder("your-personal-api-key")
    ///     .timeout(Duration::from_secs(10))
    ///     .user_agent("my-app/1.0")
    ///     .build()?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn builder(api_key: impl Into<String>) -> ClientBuilder {
        ClientBuilder {
            api_key: api_key.into(),
            base_url: DEFAULT_BASE_URL.to_owned(),
            timeout: DEFAULT_TIMEOUT,
            user_agent: DEFAULT_USER_AGENT.to_owned(),
        }
    }

    /// Sends a GET request and decodes the JSON body, treating an empty body
    /// (such as a `204 No Content`) as `T::default()`.
    pub(crate) async fn get<T>(&self, path: &str, query: &[(&str, String)]) -> Result<T>
    where
        T: DeserializeOwned + Default,
    {
        Ok(self.get_optional(path, query).await?.unwrap_or_default())
    }

    /// Sends a GET request and decodes the JSON body, returning `None` for an
    /// empty body (such as a `204 No Content`).
    pub(crate) async fn get_optional<T>(
        &self,
        path: &str,
        query: &[(&str, String)],
    ) -> Result<Option<T>>
    where
        T: DeserializeOwned,
    {
        let body = self.get_bytes(path, query, "application/json").await?;
        if body.iter().all(u8::is_ascii_whitespace) {
            return Ok(None);
        }
        serde_json::from_slice(&body)
            .map(Some)
            .map_err(|err| Error::decode(path, err))
    }

    /// Sends an authenticated GET request and returns the raw response body.
    pub(crate) async fn get_bytes(
        &self,
        path: &str,
        query: &[(&str, String)],
        accept: &'static str,
    ) -> Result<Vec<u8>> {
        let mut url = Url::parse(&format!("{}{path}", self.inner.base_url))
            .map_err(|err| Error::Config(format!("invalid request URL: {err}")))?;
        if !query.is_empty() {
            url.query_pairs_mut().extend_pairs(query);
        }

        let (mut token, fresh) = self.access_token().await?;
        let mut may_retry = !fresh;
        loop {
            let response = self
                .inner
                .http
                .get(url.clone())
                .bearer_auth(&token.value)
                .header(ACCEPT, accept)
                .send()
                .await
                .map_err(Error::http)?;
            let status = response.status();
            if status == StatusCode::UNAUTHORIZED {
                self.discard_rejected_token(&token).await;
                if may_retry {
                    (token, _) = self.access_token().await?;
                    may_retry = false;
                    continue;
                }
            }
            let body = response.bytes().await.map_err(Error::http)?;
            if !status.is_success() {
                return Err(Error::Api {
                    status: status.as_u16(),
                    body: String::from_utf8_lossy(&body).into_owned(),
                });
            }
            return Ok(body.into());
        }
    }

    /// Returns the token and whether this call obtained it from Garmin.
    async fn access_token(&self) -> Result<(Arc<AccessToken>, bool)> {
        let mut cached = self.inner.token.lock().await;
        if let Some(token) = cached.as_ref().filter(|t| Instant::now() < t.refresh_at) {
            return Ok((Arc::clone(token), false));
        }
        let token = Arc::new(self.fetch_token().await?);
        *cached = Some(Arc::clone(&token));
        Ok((token, true))
    }

    async fn discard_rejected_token(&self, rejected: &Arc<AccessToken>) {
        let mut cached = self.inner.token.lock().await;
        // A late 401 must not evict an exchange completed by another request.
        if cached.as_ref().is_some_and(|t| Arc::ptr_eq(t, rejected)) {
            *cached = None;
        }
    }

    /// Exchanges the API key for a new access token.
    async fn fetch_token(&self) -> Result<AccessToken> {
        let mut api_key = HeaderValue::try_from(format!("ApiKey {}", self.inner.api_key))
            .map_err(|_| Error::Config("the API key contains invalid characters".to_owned()))?;
        api_key.set_sensitive(true);

        let requested_at = Instant::now();
        let response = self
            .inner
            .http
            .post(format!("{}{TOKEN_PATH}", self.inner.base_url))
            .header(AUTHORIZATION, api_key)
            .header(ACCEPT, "*/*")
            .send()
            .await
            .map_err(Error::http)?;
        let status = response.status();
        let body = response.text().await.map_err(Error::http)?;
        if !status.is_success() {
            return Err(Error::Api {
                status: status.as_u16(),
                body,
            });
        }
        let value = body.trim().to_owned();
        if value.is_empty() {
            return Err(Error::decode(
                TOKEN_PATH,
                serde::de::Error::custom("the token endpoint returned an empty access token"),
            ));
        }

        Ok(AccessToken {
            value,
            refresh_at: requested_at + TOKEN_REFRESH_AFTER,
        })
    }
}

impl fmt::Debug for Client {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Client")
            .field("base_url", &self.inner.base_url)
            .finish_non_exhaustive()
    }
}

/// A builder for configuring a [`Client`].
///
/// Create one with [`Client::builder`].
///
/// # Examples
///
/// ```
/// use std::time::Duration;
///
/// # fn example() -> garmin_rs::Result<()> {
/// let client = garmin_rs::Client::builder("your-personal-api-key")
///     .timeout(Duration::from_secs(10))
///     .build()?;
/// # Ok(())
/// # }
/// ```
#[must_use]
pub struct ClientBuilder {
    api_key: String,
    base_url: String,
    timeout: Duration,
    user_agent: String,
}

impl ClientBuilder {
    /// Sets the timeout for each HTTP request, from connecting until the response
    /// body has been read.
    ///
    /// Defaults to 30 seconds.
    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// Sets the `User-Agent` header sent with every request.
    ///
    /// Defaults to `garmin-rs/<version>`.
    pub fn user_agent(mut self, user_agent: impl Into<String>) -> Self {
        self.user_agent = user_agent.into();
        self
    }

    /// Sets the base URL of the API.
    ///
    /// Defaults to `https://personal.connectapi.garmin.com`. This is mainly
    /// useful for pointing the client at a mock server in tests.
    pub fn base_url(mut self, base_url: impl Into<String>) -> Self {
        self.base_url = base_url.into();
        self
    }

    /// Builds the [`Client`].
    ///
    /// # Errors
    ///
    /// Returns [`Error::Config`] if the base URL is not an absolute `http` or
    /// `https` URL, or if the HTTP client cannot be initialized.
    pub fn build(self) -> Result<Client> {
        let base_url = self.base_url.trim_end_matches('/').to_owned();
        match Url::parse(&base_url) {
            Ok(url) if matches!(url.scheme(), "http" | "https") => {}
            _ => {
                return Err(Error::Config(format!(
                    "base URL must be an absolute http(s) URL, got {:?}",
                    self.base_url
                )));
            }
        }
        let http = reqwest::Client::builder()
            .timeout(self.timeout)
            .user_agent(self.user_agent)
            .build()
            .map_err(|err| Error::Config(format!("failed to build the HTTP client: {err}")))?;
        Ok(Client {
            inner: Arc::new(Inner {
                http,
                base_url,
                api_key: self.api_key.trim().to_owned(),
                token: Mutex::new(None),
            }),
        })
    }
}

impl fmt::Debug for ClientBuilder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ClientBuilder")
            .field("api_key", &"<redacted>")
            .field("base_url", &self.base_url)
            .field("timeout", &self.timeout)
            .field("user_agent", &self.user_agent)
            .finish()
    }
}
