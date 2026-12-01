# garmin-rs

[![crates.io](https://img.shields.io/crates/v/garmin-rs.svg)](https://crates.io/crates/garmin-rs)
[![docs.rs](https://img.shields.io/docsrs/garmin-rs)](https://docs.rs/garmin-rs)
[![MSRV](https://img.shields.io/badge/MSRV-1.85-blue.svg)](#minimum-supported-rust-version)
[![license](https://img.shields.io/crates/l/garmin-rs.svg)](#license)

An asynchronous Rust client for the
[Garmin Connect Personal API](https://developer.garmin.com/gc-developer-program/personal/).

The Personal API gives Garmin Connect users programmatic, read-only access to
their own data. `garmin-rs` wraps every endpoint with typed, documented
responses:

- **Activities**: search, details, workouts, and original file downloads (FIT, GPX, ...)
- **Daily wellness**: daily summaries, steps, stress, hydration
- **Sleep and recovery**: sleep scores and stages, HRV, Body Battery, SpO2, heart rate
- **Body**: weight measurements and goals, Fitness Age
- **More**: nutrition logs, menstrual cycle tracking, profile settings

The client handles authentication for you. It exchanges your API key for an
access token, caches the token, and refreshes it before it expires.

## Installation

```toml
[dependencies]
garmin-rs = "0.1"
tokio = { version = "1", features = ["macros", "rt-multi-thread"] }
```

## Getting an API key

1. Sign in to Garmin Connect on the web and open the
   [Personal API Key page](https://connect.garmin.com/app/settings/personalApiToken).
2. Select **Create Key**, accept the terms, choose an expiration period, and
   select **Create**.
3. Copy the key immediately. It is shown only once.

Keep the key secret. A convenient place is the `GARMIN_PERSONAL_API_KEY`
environment variable, which `Client::from_env` reads.

## Usage

```rust,no_run
use garmin_rs::chrono::NaiveDate;
use garmin_rs::{ActivitySearch, Client};

#[tokio::main]
async fn main() -> garmin_rs::Result<()> {
    let client = Client::from_env()?;

    // A day's wellness summary.
    let date = NaiveDate::from_ymd_opt(2024, 3, 15).expect("valid date");
    let summary = client.daily_summary(date).await?;
    println!("{date}: {:?} steps", summary.total_steps);

    // The five most recent runs.
    let search = ActivitySearch::new().activity_type("running").limit(5);
    for run in client.search_activities(&search).await? {
        println!(
            "{}: {:.1} km",
            run.activity_name.unwrap_or_default(),
            run.distance.unwrap_or_default() / 1000.0,
        );
    }

    // Last night's sleep.
    let sleep = client.sleep(date).await?;
    println!("slept {:?} seconds", sleep.sleep_time_seconds);
    Ok(())
}
```

Every response field is an `Option`, because Garmin omits fields that do not
apply to a user, device, or activity. Dates use [`chrono`](https://docs.rs/chrono),
which `garmin-rs` re-exports.

More examples are in the [`examples`](examples) directory. Each one reads your
key from `GARMIN_PERSONAL_API_KEY`:

```sh
GARMIN_PERSONAL_API_KEY=... cargo run --example quickstart
GARMIN_PERSONAL_API_KEY=... cargo run --example activities
GARMIN_PERSONAL_API_KEY=... cargo run --example wellness
```

## Endpoints

| Method | Returns | Garmin endpoint |
|---|---|---|
| `search_activities` | `Vec<SummarizedActivity>` | `GET /activitylist-service/activities/search/activities` |
| `activity` | `ActivitySummary` | `GET /activity-service/activity/{id}` |
| `activity_workouts` | `Vec<ActivityWorkout>` | `GET /activity-service/activity/{id}/workouts` |
| `download_activity` | `Vec<u8>` (ZIP) | `GET /download-service/files/activity/{id}` |
| `download_activity_to` | Bytes written to an async writer (with a size limit) | `GET /download-service/files/activity/{id}` |
| `daily_summary` | `DailySummary` | `GET /usersummary-service/usersummary/daily` |
| `daily_summaries` | `Vec<DailySummaryV2>` | `GET /usersummary-service/v2/dailysummaries` |
| `daily_steps` | `Vec<DailySteps>` | `GET /usersummary-service/stats/steps/daily/{start}/{end}` |
| `daily_stress` | `Vec<DailyStress>` | `GET /usersummary-service/stats/stress/daily/{start}/{end}` |
| `daily_hydration` | `Vec<DailyHydration>` | `GET /usersummary-service/stats/hydration/daily/{start}/{end}` |
| `sleep` | `DailySleep` | `GET /sleep-service/sleep/dailySleep` |
| `sleep_summaries` | `Vec<DailySleep>` | `GET /sleep-service/sleep/dailySleepSummariesByDate` |
| `hrv` | `Option<HrvChart>` | `GET /hrv-service/hrv/{date}` |
| `hrv_summaries` | `Vec<HrvSummary>` | `GET /hrv-service/hrv/daily/{start}/{end}` |
| `daily_heart_rate` | `DailyHeartRate` | `GET /wellness-service/wellness/dailyHeartRate` |
| `heart_rate_zones` | `Vec<HeartRateZones>` | `GET /biometric-service/heartRateZones/v2` |
| `body_battery` | `Vec<BodyBatteryDailyReport>` | `GET /wellness-service/wellness/bodyBattery/reports/daily` |
| `daily_spo2` | `DailySpo2` | `GET /wellness-service/wellness/daily/spo2acclimation/{date}` |
| `wellness_activities` | `Vec<WellnessActivitySummary>` | `GET /wellnessactivity-service/activity/summary/range/{start}/{end}` |
| `weight_range` | `WeightRange` | `GET /weight-service/weight/range/{start}/{end}` |
| `weigh_ins` | `Vec<WeightMeasurement>` | `GET /weight-service/weight/all/{start}/{end}` |
| `weight_goals` | `UserGoalsRange` | `GET /goal-service/goal/user/effective/weightgoal/{start}/{end}` |
| `nutrition` | `DailyNutritionSummary` | `GET /nutrition-service/food/logs/{date}` |
| `menstrual_cycle_summary` | `Option<MenstrualCycleSummary>` | `GET /periodichealth-service/menstrualcycle/summary/{date}` |
| `menstrual_cycle_day` | `Option<DetailedMenstrualCycleDay>` | `GET /periodichealth-service/menstrualcycle/dayview/{date}` |
| `fitness_age` | `FitnessAge` | `GET /fitnessage-service/fitnessage/v2/{date}` |
| `user_settings` | `UserSettings` | `GET /userprofile-service/userprofile/settings` |

See the [API documentation](https://docs.rs/garmin-rs) for parameters, date
range limits, and every response field.

## Error handling

Methods return `garmin_rs::Result<T>`. `Error::Api` carries the HTTP status for
responses Garmin rejected; helpers such as `Error::is_unauthorized` (an invalid,
expired, or revoked key) and `Error::is_timeout` cover common cases:

```rust,no_run
use garmin_rs::{Client, Error};

async fn print_activity(client: &Client, id: i64) {
    match client.activity(id).await {
        Ok(activity) => println!("{:?}", activity.activity_name),
        Err(Error::Api { status: 404, .. }) => println!("no such activity"),
        Err(err) if err.is_unauthorized() => println!("check your API key"),
        Err(err) => eprintln!("request failed: {err}"),
    }
}
```

## Cargo features

| Feature | Default | Description |
|---|---|---|
| `rustls` | yes | Use [rustls](https://docs.rs/rustls) for TLS. |
| `native-tls` | no | Use the platform's TLS library (OpenSSL, Secure Transport, or SChannel). |

To use native TLS:

```toml
[dependencies]
garmin-rs = { version = "0.1", default-features = false, features = ["native-tls"] }
```

## Minimum supported Rust version

The MSRV is Rust 1.85. Raising it is not considered a breaking change.

## Disclaimer

This is an unofficial client. It is not affiliated with or endorsed by Garmin
Ltd. Garmin and Garmin Connect are trademarks of Garmin Ltd. or its
subsidiaries. The Personal API is for personal use and is subject to Garmin's
terms.

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE) or <https://www.apache.org/licenses/LICENSE-2.0>)
- MIT license ([LICENSE-MIT](LICENSE-MIT) or <https://opensource.org/licenses/MIT>)

at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted
for inclusion in the work by you, as defined in the Apache-2.0 license, shall be
dual licensed as above, without any additional terms or conditions.
