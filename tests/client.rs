//! Integration tests against a mock Garmin API.

#![allow(clippy::too_many_lines)]

use std::time::Duration;

use chrono::NaiveDate;
use garmin_rs::models::DailySleep;
use garmin_rs::{ActivitySearch, Client, Error, SortOrder};
use wiremock::matchers::{header, headers, method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

const API_KEY: &str = "test-api-key";
const TOKEN: &str = "test-access-token";
const TOKEN_PATH: &str = "/personalapitoken-service/personal-api/personal-api-key/token";

fn date(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).unwrap()
}

fn client(server: &MockServer) -> Client {
    Client::builder(API_KEY)
        .base_url(server.uri())
        .build()
        .unwrap()
}

/// Mounts a token endpoint that expects the API key and returns `token`.
async fn mount_token(server: &MockServer, token: &str) {
    Mock::given(method("POST"))
        .and(path(TOKEN_PATH))
        .and(header(
            "authorization",
            format!("ApiKey {API_KEY}").as_str(),
        ))
        .respond_with(ResponseTemplate::new(200).set_body_string(token))
        .mount(server)
        .await;
}

fn json(body: &str) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_raw(body, "application/json")
}

/// Mounts `GET path` (authenticated with [`TOKEN`]) returning `body`.
async fn mount_get(server: &MockServer, url_path: &str, body: &str) {
    Mock::given(method("GET"))
        .and(path(url_path))
        .and(header("authorization", format!("Bearer {TOKEN}").as_str()))
        .respond_with(json(body))
        .mount(server)
        .await;
}

#[tokio::test]
async fn every_endpoint_decodes_a_fully_populated_response() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path(TOKEN_PATH))
        .respond_with(ResponseTemplate::new(200).set_body_string(TOKEN))
        .expect(1) // The token is fetched once and reused for every request.
        .mount(&server)
        .await;

    let fixtures = [
        (
            "/activity-service/activity/42",
            include_str!("fixtures/activity.json"),
        ),
        (
            "/activity-service/activity/42/workouts",
            include_str!("fixtures/activity_workouts.json"),
        ),
        (
            "/activitylist-service/activities/search/activities",
            include_str!("fixtures/search_activities.json"),
        ),
        (
            "/biometric-service/heartRateZones/v2",
            include_str!("fixtures/heart_rate_zones.json"),
        ),
        (
            "/fitnessage-service/fitnessage/v2/2024-03-15",
            include_str!("fixtures/fitness_age.json"),
        ),
        (
            "/goal-service/goal/user/effective/weightgoal/2024-03-01/2024-03-15",
            include_str!("fixtures/weight_goals.json"),
        ),
        (
            "/hrv-service/hrv/2024-03-15",
            include_str!("fixtures/hrv.json"),
        ),
        (
            "/hrv-service/hrv/daily/2024-03-01/2024-03-15",
            include_str!("fixtures/hrv_summaries.json"),
        ),
        (
            "/nutrition-service/food/logs/2024-03-15",
            include_str!("fixtures/nutrition.json"),
        ),
        (
            "/periodichealth-service/menstrualcycle/summary/2024-03-15",
            include_str!("fixtures/menstrual_cycle_summary.json"),
        ),
        (
            "/periodichealth-service/menstrualcycle/dayview/2024-03-15",
            include_str!("fixtures/menstrual_cycle_day.json"),
        ),
        (
            "/sleep-service/sleep/dailySleep",
            include_str!("fixtures/sleep.json"),
        ),
        (
            "/sleep-service/sleep/dailySleepSummariesByDate",
            include_str!("fixtures/sleep_summaries.json"),
        ),
        (
            "/userprofile-service/userprofile/settings",
            include_str!("fixtures/user_settings.json"),
        ),
        (
            "/usersummary-service/stats/hydration/daily/2024-03-01/2024-03-15",
            include_str!("fixtures/daily_hydration.json"),
        ),
        (
            "/usersummary-service/stats/steps/daily/2024-03-01/2024-03-15",
            include_str!("fixtures/daily_steps.json"),
        ),
        (
            "/usersummary-service/stats/stress/daily/2024-03-01/2024-03-15",
            include_str!("fixtures/daily_stress.json"),
        ),
        (
            "/usersummary-service/usersummary/daily",
            include_str!("fixtures/daily_summary.json"),
        ),
        (
            "/usersummary-service/v2/dailysummaries",
            include_str!("fixtures/daily_summaries.json"),
        ),
        (
            "/weight-service/weight/all/2024-03-01/2024-03-15",
            include_str!("fixtures/weigh_ins.json"),
        ),
        (
            "/weight-service/weight/range/2024-03-01/2024-03-15",
            include_str!("fixtures/weight_range.json"),
        ),
        (
            "/wellness-service/wellness/bodyBattery/reports/daily",
            include_str!("fixtures/body_battery.json"),
        ),
        (
            "/wellness-service/wellness/daily/spo2acclimation/2024-03-15",
            include_str!("fixtures/daily_spo2.json"),
        ),
        (
            "/wellness-service/wellness/dailyHeartRate",
            include_str!("fixtures/daily_heart_rate.json"),
        ),
        (
            "/wellnessactivity-service/activity/summary/range/2024-03-01/2024-03-15",
            include_str!("fixtures/wellness_activities.json"),
        ),
    ];
    for (url_path, body) in fixtures {
        mount_get(&server, url_path, body).await;
    }

    let client = client(&server);
    let (start, end) = (date(2024, 3, 1), date(2024, 3, 15));
    let timestamp = date(2024, 3, 15).and_hms_opt(7, 30, 0);

    let activity = client.activity(42).await.unwrap();
    assert_eq!(activity.activity_id, Some(7));
    assert_eq!(
        activity.activity_uuid.as_deref(),
        Some("3f1c1f4e-2b7a-4d43-9a39-6f0a3c7e5b21")
    );
    let stats = activity.summary.unwrap();
    assert_eq!(stats.distance, Some(1.5));
    assert_eq!(stats.start_time_gmt, timestamp);
    assert_eq!(client.activity_workouts(42).await.unwrap().len(), 1);

    let activities = client
        .search_activities(&ActivitySearch::new())
        .await
        .unwrap();
    assert_eq!(
        activities[0].activity_type.as_ref().unwrap().type_id,
        Some(7)
    );

    assert_eq!(client.heart_rate_zones().await.unwrap().len(), 1);
    let fitness_age = client.fitness_age(end).await.unwrap();
    assert_eq!(fitness_age.fitness_age, Some(1.5));
    assert_eq!(fitness_age.last_updated, timestamp);
    let components = fitness_age.components.unwrap();
    assert!(components["exampleKey"].is_some());
    assert!(components["nullKey"].is_none());

    let goals = client.weight_goals(start, end).await.unwrap();
    assert_eq!(goals.user_goals.unwrap()[0].start_date, Some(end));
    assert!(client.hrv(end).await.unwrap().is_some());
    assert_eq!(client.hrv_summaries(start, end).await.unwrap().len(), 1);

    let nutrition = client.nutrition(end).await.unwrap();
    assert_eq!(
        nutrition.day_start_time,
        chrono::NaiveTime::from_hms_opt(7, 30, 0)
    );
    assert!(client.menstrual_cycle_summary(end).await.unwrap().is_some());
    assert!(
        client
            .menstrual_cycle_day(end, end)
            .await
            .unwrap()
            .is_some()
    );

    assert_eq!(client.sleep(end).await.unwrap().calendar_date, Some(end));
    assert_eq!(client.sleep_summaries(start, end).await.unwrap().len(), 1);
    assert!(client.user_settings().await.unwrap().display_name.is_some());

    assert_eq!(client.daily_hydration(start, end).await.unwrap().len(), 1);
    assert_eq!(
        client.daily_steps(start, end).await.unwrap()[0].total_steps,
        Some(7)
    );
    assert_eq!(client.daily_stress(start, end).await.unwrap().len(), 1);
    assert_eq!(
        client.daily_summary(end).await.unwrap().calendar_date,
        Some(end)
    );
    assert_eq!(client.daily_summaries(start, end).await.unwrap().len(), 1);

    assert_eq!(client.weigh_ins(start, end).await.unwrap().len(), 1);
    assert!(
        client
            .weight_range(start, end)
            .await
            .unwrap()
            .total_average
            .is_some()
    );

    let body_battery = client.body_battery(start, end).await.unwrap();
    let rows = body_battery[0].body_battery_values_array.as_ref().unwrap();
    assert_eq!(rows[0][1], 42);
    assert!(
        client
            .daily_spo2(end)
            .await
            .unwrap()
            .spo2_hourly_averages
            .is_some()
    );
    assert!(
        client
            .daily_heart_rate(end)
            .await
            .unwrap()
            .heart_rate_values
            .is_some()
    );
    assert_eq!(
        client.wellness_activities(start, end).await.unwrap().len(),
        1
    );
}

#[tokio::test]
async fn models_round_trip_through_serde() {
    let summary: garmin_rs::models::DailySummary =
        serde_json::from_str(include_str!("fixtures/daily_summary.json")).unwrap();
    let json = serde_json::to_string(&summary).unwrap();
    let again: garmin_rs::models::DailySummary = serde_json::from_str(&json).unwrap();
    assert_eq!(summary, again);
}

#[tokio::test]
async fn query_parameters_are_sent() {
    let server = MockServer::start().await;
    mount_token(&server, TOKEN).await;
    Mock::given(method("GET"))
        .and(path("/activitylist-service/activities/search/activities"))
        .and(query_param("activityType", "running"))
        .and(query_param("startDate", "2024-03-01"))
        .and(query_param("sortOrder", "asc"))
        .and(query_param("minDuration", "1800"))
        .and(query_param("limit", "5"))
        .respond_with(json("[]"))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/sleep-service/sleep/dailySleepSummariesByDate"))
        .and(query_param("startDate", "2024-03-01"))
        .and(query_param("endDate", "2024-03-15"))
        .respond_with(json("[]"))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/weight-service/weight/range/2024-03-01/2024-03-15"))
        .and(query_param("includeAll", "true"))
        .respond_with(json("{}"))
        .expect(1)
        .mount(&server)
        .await;

    let client = client(&server);
    let search = ActivitySearch::new()
        .activity_type("running")
        .start_date(date(2024, 3, 1))
        .sort_order(SortOrder::Ascending)
        .min_duration(Duration::from_secs(1800))
        .limit(5);
    assert_eq!(client.search_activities(&search).await.unwrap(), Vec::new());
    let (start, end) = (date(2024, 3, 1), date(2024, 3, 15));
    assert_eq!(
        client.sleep_summaries(start, end).await.unwrap(),
        Vec::new()
    );
    client.weight_range(start, end).await.unwrap();
}

#[tokio::test]
async fn no_content_is_none_or_empty() {
    let server = MockServer::start().await;
    mount_token(&server, TOKEN).await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(204))
        .mount(&server)
        .await;

    let client = client(&server);
    let day = date(2024, 3, 15);
    assert_eq!(client.hrv(day).await.unwrap(), None);
    assert_eq!(client.hrv_summaries(day, day).await.unwrap(), Vec::new());
    assert_eq!(client.menstrual_cycle_summary(day).await.unwrap(), None);
    assert_eq!(client.menstrual_cycle_day(day, day).await.unwrap(), None);
    assert_eq!(client.daily_summaries(day, day).await.unwrap(), Vec::new());
    assert_eq!(client.daily_steps(day, day).await.unwrap(), Vec::new());
    assert_eq!(client.sleep(day).await.unwrap(), DailySleep::default());
}

#[tokio::test]
async fn download_returns_raw_bytes() {
    let server = MockServer::start().await;
    mount_token(&server, TOKEN).await;
    let zip = b"PK\x03\x04 not really a zip".to_vec();
    Mock::given(method("GET"))
        .and(path("/download-service/files/activity/42"))
        .and(headers(
            "accept",
            vec![
                "application/zip",
                "application/x-zip-compressed",
                "application/octet-stream",
            ],
        ))
        .respond_with(
            ResponseTemplate::new(200).set_body_raw(zip.clone(), "application/x-zip-compressed"),
        )
        .mount(&server)
        .await;

    let client = client(&server);
    assert_eq!(client.download_activity(42).await.unwrap(), zip);
    let mut output = Vec::new();
    let size = zip.len() as u64;
    assert_eq!(
        client
            .download_activity_to(42, &mut output, size)
            .await
            .unwrap(),
        size
    );
    assert_eq!(output, zip);

    let mut existing = b"prefix".to_vec();
    let err = client
        .download_activity_to(42, &mut existing, size - 1)
        .await
        .unwrap_err();
    assert!(matches!(err, Error::DownloadTooLarge { .. }));
    assert_eq!(existing, b"prefix");

    let (mut writer, reader) = tokio::io::duplex(16);
    drop(reader);
    let err = client
        .download_activity_to(42, &mut writer, size)
        .await
        .unwrap_err();
    assert!(matches!(err, Error::Write(_)));
}

#[tokio::test]
async fn download_enforces_limit_without_content_length() {
    let server = MockServer::start().await;
    mount_token(&server, TOKEN).await;
    Mock::given(method("GET"))
        .and(path("/download-service/files/activity/42"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("transfer-encoding", "chunked")
                .set_body_bytes(b"12345".to_vec()),
        )
        .mount(&server)
        .await;

    let client = client(&server);
    let mut output = Vec::new();
    assert_eq!(
        client
            .download_activity_to(42, &mut output, 5)
            .await
            .unwrap(),
        5
    );
    assert_eq!(output, b"12345");
    output.clear();
    let err = client
        .download_activity_to(42, &mut output, 4)
        .await
        .unwrap_err();
    assert!(matches!(err, Error::DownloadTooLarge { max_bytes: 4 }));
    assert!(output.len() <= 4);
}

#[tokio::test]
async fn rejected_cached_token_is_refreshed_once() {
    let server = MockServer::start().await;
    // The first token is accepted once, then rejected; the second is accepted.
    Mock::given(method("POST"))
        .and(path(TOKEN_PATH))
        .respond_with(ResponseTemplate::new(200).set_body_string("token-1"))
        .up_to_n_times(1)
        .with_priority(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path(TOKEN_PATH))
        .respond_with(ResponseTemplate::new(200).set_body_string("token-2"))
        .with_priority(2)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(header("authorization", "Bearer token-1"))
        .respond_with(json("{}"))
        .up_to_n_times(1)
        .with_priority(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(header("authorization", "Bearer token-1"))
        .respond_with(ResponseTemplate::new(401))
        .with_priority(2)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(header("authorization", "Bearer token-2"))
        .respond_with(json("{}"))
        .expect(1)
        .mount(&server)
        .await;

    let client = client(&server);
    client.user_settings().await.unwrap();
    client.user_settings().await.unwrap();
}

#[tokio::test]
async fn rejected_fresh_token_is_not_retried() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path(TOKEN_PATH))
        .respond_with(ResponseTemplate::new(200).set_body_string(TOKEN))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(401))
        .expect(1)
        .mount(&server)
        .await;

    let err = client(&server).user_settings().await.unwrap_err();
    assert!(err.is_unauthorized());
}

#[tokio::test]
async fn invalid_api_key_is_reported() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path(TOKEN_PATH))
        .respond_with(ResponseTemplate::new(401))
        .mount(&server)
        .await;

    let err = client(&server).user_settings().await.unwrap_err();
    assert!(err.is_unauthorized());
    assert_eq!(err.to_string(), "Garmin API returned HTTP 401");
}

#[tokio::test]
async fn api_errors_include_status_and_body() {
    let server = MockServer::start().await;
    mount_token(&server, TOKEN).await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(400).set_body_string(r#"{"error":"BAD_REQUEST"}"#))
        .mount(&server)
        .await;

    let err = client(&server).activity(1).await.unwrap_err();
    match &err {
        Error::Api { status, body } => {
            assert_eq!(*status, 400);
            assert_eq!(body, r#"{"error":"BAD_REQUEST"}"#);
        }
        other => panic!("unexpected error: {other:?}"),
    }
    assert_eq!(
        err.to_string(),
        r#"Garmin API returned HTTP 400: {"error":"BAD_REQUEST"}"#
    );
}

#[tokio::test]
async fn invalid_json_is_a_decode_error() {
    let server = MockServer::start().await;
    mount_token(&server, TOKEN).await;
    Mock::given(method("GET"))
        .respond_with(json("<html>oops</html>"))
        .mount(&server)
        .await;

    let err = client(&server).user_settings().await.unwrap_err();
    assert!(
        matches!(&err, Error::Decode { path, .. } if path == "/userprofile-service/userprofile/settings"),
        "{err:?}"
    );
    assert!(std::error::Error::source(&err).is_some());
}

#[tokio::test]
async fn connection_failures_are_http_errors() {
    let client = Client::builder(API_KEY)
        .base_url("http://127.0.0.1:1")
        .build()
        .unwrap();
    let err = client.user_settings().await.unwrap_err();
    assert!(matches!(err, Error::Http(_)), "{err:?}");
    assert!(err.is_connect());
    assert_eq!(err.status(), None);
}

#[tokio::test]
async fn user_agent_is_configurable() {
    let server = MockServer::start().await;
    mount_token(&server, TOKEN).await;
    Mock::given(method("GET"))
        .and(path("/biometric-service/heartRateZones/v2"))
        .and(header(
            "user-agent",
            concat!("garmin-rs/", env!("CARGO_PKG_VERSION")),
        ))
        .respond_with(json("[]"))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/userprofile-service/userprofile/settings"))
        .and(header("user-agent", "my-app/1.0"))
        .respond_with(json("{}"))
        .expect(1)
        .mount(&server)
        .await;

    client(&server).heart_rate_zones().await.unwrap();
    Client::builder(API_KEY)
        .base_url(server.uri())
        .user_agent("my-app/1.0")
        .build()
        .unwrap()
        .user_settings()
        .await
        .unwrap();
}

#[tokio::test]
async fn base_url_trailing_slash_is_ignored() {
    let server = MockServer::start().await;
    mount_token(&server, TOKEN).await;
    mount_get(&server, "/userprofile-service/userprofile/settings", "{}").await;

    let client = Client::builder(API_KEY)
        .base_url(format!("{}/", server.uri()))
        .build()
        .unwrap();
    client.user_settings().await.unwrap();
}

#[test]
fn invalid_base_url_is_rejected() {
    for url in ["not a url", "ftp://example.com", "/relative"] {
        let err = Client::builder(API_KEY).base_url(url).build().unwrap_err();
        assert!(matches!(err, Error::Config(_)), "{url}: {err:?}");
    }
}

#[test]
fn debug_output_does_not_leak_the_api_key() {
    let builder = Client::builder(API_KEY);
    assert!(!format!("{builder:?}").contains(API_KEY));
    let client = builder.build().unwrap();
    assert!(!format!("{client:?}").contains(API_KEY));
}

#[test]
fn client_is_thread_safe_and_cloneable() {
    fn assert_traits<T: Send + Sync + Clone + 'static>() {}
    fn assert_error<T: std::error::Error + Send + Sync + 'static>() {}
    assert_traits::<Client>();
    assert_error::<Error>();
}
