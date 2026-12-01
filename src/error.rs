use std::error::Error as StdError;
use std::fmt;

/// A specialized [`Result`](std::result::Result) type for this crate.
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Errors returned by [`Client`](crate::Client).
///
/// # Examples
///
/// ```no_run
/// # async fn example(client: garmin_rs::Client) {
/// use garmin_rs::Error;
///
/// match client.activity(123_456_789).await {
///     Ok(activity) => println!("{:?}", activity.activity_name),
///     Err(Error::Api { status: 404, .. }) => println!("no such activity"),
///     Err(err) if err.is_unauthorized() => println!("check your API key: {err}"),
///     Err(err) => eprintln!("request failed: {err}"),
/// }
/// # }
/// ```
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    /// Garmin responded with an unsuccessful HTTP status code.
    ///
    /// A `401` from any endpoint usually means the API key is invalid, expired, or
    /// revoked. A `400` usually means a parameter was rejected, for example a date
    /// range longer than the endpoint allows.
    Api {
        /// The HTTP status code.
        status: u16,
        /// The response body, which is often empty or `{}`.
        body: String,
    },
    /// The request could not be completed: for example a connection, TLS, or
    /// timeout error. Use [`Error::is_timeout`] and [`Error::is_connect`] to
    /// inspect it.
    Http(Box<dyn StdError + Send + Sync>),
    /// The activity archive exceeds the download's byte limit.
    DownloadTooLarge {
        /// The maximum number of bytes the caller agreed to write.
        max_bytes: u64,
    },
    /// The destination could not accept data from an activity download.
    Write(std::io::Error),
    /// The response body could not be decoded.
    Decode {
        /// The API path that returned the body.
        path: String,
        /// The underlying JSON error, which includes the line and column.
        source: serde_json::Error,
    },
    /// The client was configured incorrectly, for example with an invalid base
    /// URL or a missing API key.
    Config(String),
}

impl Error {
    /// Returns the HTTP status code if Garmin responded with an error status.
    pub fn status(&self) -> Option<u16> {
        match self {
            Self::Api { status, .. } => Some(*status),
            _ => None,
        }
    }

    /// Returns `true` if Garmin responded with `401 Unauthorized`.
    ///
    /// This usually means the API key is invalid, expired, or has been revoked.
    pub fn is_unauthorized(&self) -> bool {
        self.status() == Some(401)
    }

    /// Returns `true` if the request timed out.
    pub fn is_timeout(&self) -> bool {
        self.reqwest().is_some_and(reqwest::Error::is_timeout)
    }

    /// Returns `true` if the error occurred while connecting to Garmin.
    pub fn is_connect(&self) -> bool {
        self.reqwest().is_some_and(reqwest::Error::is_connect)
    }

    fn reqwest(&self) -> Option<&reqwest::Error> {
        match self {
            Self::Http(err) => err.downcast_ref(),
            _ => None,
        }
    }

    pub(crate) fn decode(path: &str, source: serde_json::Error) -> Self {
        Self::Decode {
            path: path.to_owned(),
            source,
        }
    }

    // Deliberately not a `From` impl, so `reqwest` stays out of the public API.
    pub(crate) fn http(err: reqwest::Error) -> Self {
        Self::Http(Box::new(err))
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Api { status, body } => {
                write!(f, "Garmin API returned HTTP {status}")?;
                let body = body.trim();
                if !body.is_empty() && body != "{}" {
                    write!(f, ": {body}")?;
                }
                Ok(())
            }
            Self::Http(err) => write!(f, "HTTP request failed: {err}"),
            Self::DownloadTooLarge { max_bytes } => {
                write!(f, "activity download exceeds the {max_bytes}-byte limit")
            }
            Self::Write(err) => write!(f, "failed to write activity download: {err}"),
            Self::Decode { path, source } => {
                write!(f, "failed to decode response from {path}: {source}")
            }
            Self::Config(msg) => write!(f, "invalid configuration: {msg}"),
        }
    }
}

impl StdError for Error {
    fn source(&self) -> Option<&(dyn StdError + 'static)> {
        match self {
            Self::Http(err) => Some(err.as_ref()),
            Self::Write(err) => Some(err),
            Self::Decode { source, .. } => Some(source),
            Self::Api { .. } | Self::Config(_) | Self::DownloadTooLarge { .. } => None,
        }
    }
}
