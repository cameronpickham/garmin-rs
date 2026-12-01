//! Endpoint methods on [`Client`], one per Garmin Connect Personal API operation.

use chrono::NaiveDate;
use serde::Deserialize;
use tokio::io::{AsyncWrite, AsyncWriteExt};

use crate::models::{
    ActivitySummary, ActivityWorkout, BodyBatteryDailyReport, DailyHeartRate, DailyHydration,
    DailyNutritionSummary, DailySleep, DailySpo2, DailySteps, DailyStress, DailySummary,
    DailySummaryV2, DetailedMenstrualCycleDay, FitnessAge, HeartRateZones, HrvChart, HrvSummary,
    MenstrualCycleSummary, SummarizedActivity, UserGoalsRange, UserSettings, WeightMeasurement,
    WeightRange, WellnessActivitySummary,
};
use crate::{ActivitySearch, Client, Error, Result};

/// The `{"data": [...]}` wrapper returned by the daily summaries endpoint.
#[derive(Deserialize)]
struct DataList<T> {
    data: Option<Vec<T>>,
}

/// The wrapper returned by the HRV daily summaries endpoint.
#[derive(Deserialize)]
struct HrvSummaries {
    #[serde(rename = "hrvSummaries")]
    hrv_summaries: Option<Vec<HrvSummary>>,
}

impl Client {
    // ----------------------------------------------------------------- Activities

    /// Searches the user's activities.
    ///
    /// Results are paginated: use [`ActivitySearch::start`] and
    /// [`ActivitySearch::limit`] to page through them. With no filters, the 99
    /// most recent activities are returned, newest first.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Api`](crate::Error::Api) with status `400` if a filter is
    /// invalid, for example an unknown activity type. See [`Error`](crate::Error)
    /// for other failures.
    ///
    /// # Examples
    ///
    /// Print the ten most recent runs:
    ///
    /// ```no_run
    /// # async fn example(client: garmin_rs::Client) -> garmin_rs::Result<()> {
    /// use garmin_rs::ActivitySearch;
    ///
    /// let search = ActivitySearch::new().activity_type("running").limit(10);
    /// for activity in client.search_activities(&search).await? {
    ///     println!(
    ///         "{} {:.1} km",
    ///         activity.activity_name.unwrap_or_default(),
    ///         activity.distance.unwrap_or_default() / 1000.0,
    ///     );
    /// }
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// Page through every activity:
    ///
    /// ```no_run
    /// # async fn example(client: garmin_rs::Client) -> garmin_rs::Result<()> {
    /// use garmin_rs::ActivitySearch;
    ///
    /// const PAGE: u32 = 100;
    /// let mut all = Vec::new();
    /// loop {
    ///     let search = ActivitySearch::new().start(all.len() as u32).limit(PAGE);
    ///     let page = client.search_activities(&search).await?;
    ///     let done = page.len() < PAGE as usize;
    ///     all.extend(page);
    ///     if done {
    ///         break;
    ///     }
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub async fn search_activities(
        &self,
        search: &ActivitySearch,
    ) -> Result<Vec<SummarizedActivity>> {
        self.get(
            "/activitylist-service/activities/search/activities",
            &search.to_query(),
        )
        .await
    }

    /// Returns the summary, metadata, measurements, and split summaries of an
    /// activity.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Api`](crate::Error::Api) with status `404` if no activity
    /// has this ID, or `403` if it belongs to another user. See
    /// [`Error`](crate::Error) for other failures.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # async fn example(client: garmin_rs::Client) -> garmin_rs::Result<()> {
    /// let activity = client.activity(12_345_678_901).await?;
    /// if let Some(stats) = activity.summary {
    ///     println!("average heart rate: {:?} bpm", stats.average_hr);
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub async fn activity(&self, activity_id: i64) -> Result<ActivitySummary> {
        self.get(&format!("/activity-service/activity/{activity_id}"), &[])
            .await
    }

    /// Returns the structured workouts performed during an activity.
    ///
    /// The list is empty if the activity did not follow a workout.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Api`](crate::Error::Api) with status `404` if no activity
    /// has this ID. See [`Error`](crate::Error) for other failures.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # async fn example(client: garmin_rs::Client) -> garmin_rs::Result<()> {
    /// for workout in client.activity_workouts(12_345_678_901).await? {
    ///     println!("{:?}", workout.workout_name);
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub async fn activity_workouts(&self, activity_id: i64) -> Result<Vec<ActivityWorkout>> {
        self.get(
            &format!("/activity-service/activity/{activity_id}/workouts"),
            &[],
        )
        .await
    }

    /// Downloads the file originally uploaded for an activity, such as a FIT file
    /// recorded by a device.
    ///
    /// Garmin returns the file inside a ZIP archive; the archive's bytes are
    /// returned as-is. Use [`Self::download_activity_to`] to stream a large archive
    /// directly to a writer.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Api`](crate::Error::Api) if the activity does not exist or
    /// has no original file (for example, a manually entered activity). See
    /// [`Error`](crate::Error) for other failures.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # async fn example(client: garmin_rs::Client) -> Result<(), Box<dyn std::error::Error>> {
    /// let zip = client.download_activity(12_345_678_901).await?;
    /// std::fs::write("activity.zip", zip)?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn download_activity(&self, activity_id: i64) -> Result<Vec<u8>> {
        let response = self.activity_download_response(activity_id).await?;
        Ok(response.bytes().await.map_err(Error::http)?.into())
    }

    /// Writes the original activity archive to a destination as bytes arrive
    /// and returns the number of bytes written. The caller owns and flushes the writer.
    ///
    /// # Errors
    ///
    /// Returns [`Error::DownloadTooLarge`] if the archive exceeds `max_bytes`,
    /// even when the server omits its length. [`Error::Write`] reports destination
    /// errors. A failed transfer can leave a partial archive in the destination.
    /// To publish only complete downloads, write to a temporary file and rename
    /// it after the download and flush succeed. See [`Error`] for HTTP failures.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # async fn example(client: &garmin_rs::Client, file: &mut tokio::fs::File) -> garmin_rs::Result<()> {
    /// let size = client.download_activity_to(42, file, 100 * 1024 * 1024).await?;
    /// println!("Downloaded {size} bytes");
    /// # Ok(())
    /// # }
    /// ```
    pub async fn download_activity_to(
        &self,
        activity_id: i64,
        destination: &mut (impl AsyncWrite + Unpin + ?Sized),
        max_bytes: u64,
    ) -> Result<u64> {
        let mut response = self.activity_download_response(activity_id).await?;
        if response
            .content_length()
            .is_some_and(|size| size > max_bytes)
        {
            return Err(Error::DownloadTooLarge { max_bytes });
        }
        let mut written = 0;
        while let Some(chunk) = response.chunk().await.map_err(Error::http)? {
            let len = chunk.len() as u64;
            if len > max_bytes - written {
                return Err(Error::DownloadTooLarge { max_bytes });
            }
            destination.write_all(&chunk).await.map_err(Error::Write)?;
            written += len;
        }
        Ok(written)
    }

    async fn activity_download_response(&self, activity_id: i64) -> Result<reqwest::Response> {
        self.get_response(
            &format!("/download-service/files/activity/{activity_id}"),
            &[],
            "application/zip, application/x-zip-compressed, application/octet-stream",
        )
        .await
    }

    // ------------------------------------------------------------ Daily summaries

    /// Returns the wellness summary for a day: steps, calories, heart rate,
    /// stress, Body Battery, intensity minutes, and more.
    ///
    /// # Errors
    ///
    /// See [`Error`](crate::Error).
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # async fn example(client: garmin_rs::Client) -> garmin_rs::Result<()> {
    /// use garmin_rs::chrono::NaiveDate;
    ///
    /// let date = NaiveDate::from_ymd_opt(2024, 3, 15).expect("valid date");
    /// let summary = client.daily_summary(date).await?;
    /// println!(
    ///     "{:?} steps, resting heart rate {:?} bpm",
    ///     summary.total_steps, summary.resting_heart_rate,
    /// );
    /// # Ok(())
    /// # }
    /// ```
    pub async fn daily_summary(&self, date: NaiveDate) -> Result<DailySummary> {
        self.get(
            "/usersummary-service/usersummary/daily",
            &[("calendarDate", date.to_string())],
        )
        .await
    }

    /// Returns daily wellness summaries for each day from `start` to `end`
    /// (inclusive), grouped into calories, heart rate, stress, Body Battery,
    /// respiration, SpO2, and other sections.
    ///
    /// The range can span at most one year.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Api`](crate::Error::Api) with status `400` if the range is
    /// invalid or too long. See [`Error`](crate::Error) for other failures.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # async fn example(client: garmin_rs::Client) -> garmin_rs::Result<()> {
    /// use garmin_rs::chrono::NaiveDate;
    ///
    /// let start = NaiveDate::from_ymd_opt(2024, 3, 1).expect("valid date");
    /// let end = NaiveDate::from_ymd_opt(2024, 3, 31).expect("valid date");
    /// for day in client.daily_summaries(start, end).await? {
    ///     let resting = day.heart_rate.and_then(|hr| hr.resting_value);
    ///     println!("{:?}: resting heart rate {resting:?}", day.calendar_date);
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub async fn daily_summaries(
        &self,
        start: NaiveDate,
        end: NaiveDate,
    ) -> Result<Vec<DailySummaryV2>> {
        let list: Option<DataList<DailySummaryV2>> = self
            .get_optional(
                "/usersummary-service/v2/dailysummaries",
                &[
                    ("startDate", start.to_string()),
                    ("endDate", end.to_string()),
                ],
            )
            .await?;
        Ok(list.and_then(|list| list.data).unwrap_or_default())
    }

    /// Returns total steps, distance, and step goal for each day from `start` to
    /// `end` (inclusive).
    ///
    /// The range can span at most 28 days.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Api`](crate::Error::Api) with status `400` if the range is
    /// invalid or too long. See [`Error`](crate::Error) for other failures.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # async fn example(client: garmin_rs::Client) -> garmin_rs::Result<()> {
    /// use garmin_rs::chrono::{Days, NaiveDate};
    ///
    /// let end = NaiveDate::from_ymd_opt(2024, 3, 31).expect("valid date");
    /// let start = end - Days::new(6);
    /// for day in client.daily_steps(start, end).await? {
    ///     println!("{:?}: {:?} / {:?}", day.calendar_date, day.total_steps, day.step_goal);
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub async fn daily_steps(&self, start: NaiveDate, end: NaiveDate) -> Result<Vec<DailySteps>> {
        self.get(
            &format!("/usersummary-service/stats/steps/daily/{start}/{end}"),
            &[],
        )
        .await
    }

    /// Returns stress statistics for each day from `start` to `end` (inclusive).
    ///
    /// The range can span at most 28 days. Each day's
    /// [`values`](DailyStress::values) map holds `overallStressLevel` and the
    /// time, in seconds, spent at each stress level.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Api`](crate::Error::Api) with status `400` if the range is
    /// invalid or too long. See [`Error`](crate::Error) for other failures.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # async fn example(client: garmin_rs::Client) -> garmin_rs::Result<()> {
    /// use garmin_rs::chrono::NaiveDate;
    ///
    /// let start = NaiveDate::from_ymd_opt(2024, 3, 1).expect("valid date");
    /// let end = NaiveDate::from_ymd_opt(2024, 3, 7).expect("valid date");
    /// for day in client.daily_stress(start, end).await? {
    ///     let level = day
    ///         .values
    ///         .as_ref()
    ///         .and_then(|values| values.get("overallStressLevel").copied().flatten());
    ///     println!("{:?}: {level:?}", day.calendar_date);
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub async fn daily_stress(&self, start: NaiveDate, end: NaiveDate) -> Result<Vec<DailyStress>> {
        self.get(
            &format!("/usersummary-service/stats/stress/daily/{start}/{end}"),
            &[],
        )
        .await
    }

    /// Returns hydration totals for each day from `start` to `end` (inclusive).
    ///
    /// The range can span at most 31 days. Days without hydration data are
    /// omitted.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Api`](crate::Error::Api) with status `400` if the range is
    /// invalid or too long. See [`Error`](crate::Error) for other failures.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # async fn example(client: garmin_rs::Client) -> garmin_rs::Result<()> {
    /// use garmin_rs::chrono::NaiveDate;
    ///
    /// let start = NaiveDate::from_ymd_opt(2024, 3, 1).expect("valid date");
    /// let end = NaiveDate::from_ymd_opt(2024, 3, 31).expect("valid date");
    /// for day in client.daily_hydration(start, end).await? {
    ///     println!("{:?}: {:?} ml", day.calendar_date, day.value_in_ml);
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub async fn daily_hydration(
        &self,
        start: NaiveDate,
        end: NaiveDate,
    ) -> Result<Vec<DailyHydration>> {
        self.get(
            &format!("/usersummary-service/stats/hydration/daily/{start}/{end}"),
            &[],
        )
        .await
    }

    // ---------------------------------------------------------------------- Sleep

    /// Returns sleep data for the night ending on `date`: timing, sleep stages,
    /// sleep scores, and sleep need.
    ///
    /// Fields are `None` if the user did not record sleep that night.
    ///
    /// # Errors
    ///
    /// See [`Error`](crate::Error).
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # async fn example(client: garmin_rs::Client) -> garmin_rs::Result<()> {
    /// use garmin_rs::chrono::NaiveDate;
    ///
    /// let date = NaiveDate::from_ymd_opt(2024, 3, 15).expect("valid date");
    /// let sleep = client.sleep(date).await?;
    /// if let Some(seconds) = sleep.sleep_time_seconds {
    ///     println!("slept {:.1} hours", f64::from(seconds) / 3600.0);
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub async fn sleep(&self, date: NaiveDate) -> Result<DailySleep> {
        self.get(
            "/sleep-service/sleep/dailySleep",
            &[("date", date.to_string())],
        )
        .await
    }

    /// Returns sleep data for each night from `start` to `end` (inclusive).
    ///
    /// The range can span at most 31 days.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Api`](crate::Error::Api) with status `400` if the range is
    /// invalid or too long. See [`Error`](crate::Error) for other failures.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # async fn example(client: garmin_rs::Client) -> garmin_rs::Result<()> {
    /// use garmin_rs::chrono::NaiveDate;
    ///
    /// let start = NaiveDate::from_ymd_opt(2024, 3, 1).expect("valid date");
    /// let end = NaiveDate::from_ymd_opt(2024, 3, 7).expect("valid date");
    /// for night in client.sleep_summaries(start, end).await? {
    ///     let score = night
    ///         .sleep_scores
    ///         .as_ref()
    ///         .and_then(|scores| scores.get("overall").cloned().flatten())
    ///         .and_then(|overall| overall.value);
    ///     println!("{:?}: sleep score {score:?}", night.calendar_date);
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub async fn sleep_summaries(
        &self,
        start: NaiveDate,
        end: NaiveDate,
    ) -> Result<Vec<DailySleep>> {
        self.get(
            "/sleep-service/sleep/dailySleepSummariesByDate",
            &[
                ("startDate", start.to_string()),
                ("endDate", end.to_string()),
            ],
        )
        .await
    }

    // ------------------------------------------------------------------------ HRV

    /// Returns the heart rate variability (HRV) summary and individual readings
    /// recorded during the night ending on `date`.
    ///
    /// Returns `Ok(None)` if there is no HRV data for that date.
    ///
    /// # Errors
    ///
    /// See [`Error`](crate::Error).
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # async fn example(client: garmin_rs::Client) -> garmin_rs::Result<()> {
    /// use garmin_rs::chrono::NaiveDate;
    ///
    /// let date = NaiveDate::from_ymd_opt(2024, 3, 15).expect("valid date");
    /// match client.hrv(date).await? {
    ///     Some(hrv) => println!("{} readings", hrv.hrv_readings.unwrap_or_default().len()),
    ///     None => println!("no HRV data"),
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub async fn hrv(&self, date: NaiveDate) -> Result<Option<HrvChart>> {
        self.get_optional(&format!("/hrv-service/hrv/{date}"), &[])
            .await
    }

    /// Returns heart rate variability (HRV) summaries for each night from `start`
    /// to `end` (inclusive).
    ///
    /// Nights without HRV data are omitted.
    ///
    /// # Errors
    ///
    /// See [`Error`](crate::Error).
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # async fn example(client: garmin_rs::Client) -> garmin_rs::Result<()> {
    /// use garmin_rs::chrono::NaiveDate;
    ///
    /// let start = NaiveDate::from_ymd_opt(2024, 3, 1).expect("valid date");
    /// let end = NaiveDate::from_ymd_opt(2024, 3, 7).expect("valid date");
    /// for night in client.hrv_summaries(start, end).await? {
    ///     println!("{:?}: {:?} ms ({:?})", night.calendar_date, night.last_night_avg, night.status);
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub async fn hrv_summaries(&self, start: NaiveDate, end: NaiveDate) -> Result<Vec<HrvSummary>> {
        let summaries: Option<HrvSummaries> = self
            .get_optional(&format!("/hrv-service/hrv/daily/{start}/{end}"), &[])
            .await?;
        Ok(summaries
            .and_then(|summaries| summaries.hrv_summaries)
            .unwrap_or_default())
    }

    // ----------------------------------------------------------------- Heart rate

    /// Returns heart rate readings and statistics (minimum, maximum, and resting)
    /// for a day.
    ///
    /// # Errors
    ///
    /// See [`Error`](crate::Error).
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # async fn example(client: garmin_rs::Client) -> garmin_rs::Result<()> {
    /// use garmin_rs::chrono::NaiveDate;
    ///
    /// let date = NaiveDate::from_ymd_opt(2024, 3, 15).expect("valid date");
    /// let heart_rate = client.daily_heart_rate(date).await?;
    /// println!(
    ///     "resting {:?}, max {:?}",
    ///     heart_rate.resting_heart_rate, heart_rate.max_heart_rate,
    /// );
    /// # Ok(())
    /// # }
    /// ```
    pub async fn daily_heart_rate(&self, date: NaiveDate) -> Result<DailyHeartRate> {
        self.get(
            "/wellness-service/wellness/dailyHeartRate",
            &[("date", date.to_string())],
        )
        .await
    }

    /// Returns the user's heart rate zone configuration for each sport.
    ///
    /// If the user has not configured zones, Garmin's defaults are returned.
    ///
    /// # Errors
    ///
    /// See [`Error`](crate::Error).
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # async fn example(client: garmin_rs::Client) -> garmin_rs::Result<()> {
    /// for zones in client.heart_rate_zones().await? {
    ///     println!("{:?}: max heart rate {:?}", zones.sport, zones.max_heart_rate_used);
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub async fn heart_rate_zones(&self) -> Result<Vec<HeartRateZones>> {
        self.get("/biometric-service/heartRateZones/v2", &[]).await
    }

    // -------------------------------------------------- Body Battery, SpO2, wellness

    /// Returns Body Battery reports for each day from `start` to `end`
    /// (inclusive), including raw readings and the events that charged or drained
    /// Body Battery.
    ///
    /// The range can span at most 31 days.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Api`](crate::Error::Api) with status `400` if the range is
    /// invalid or too long. See [`Error`](crate::Error) for other failures.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # async fn example(client: garmin_rs::Client) -> garmin_rs::Result<()> {
    /// use garmin_rs::chrono::NaiveDate;
    ///
    /// let start = NaiveDate::from_ymd_opt(2024, 3, 1).expect("valid date");
    /// let end = NaiveDate::from_ymd_opt(2024, 3, 7).expect("valid date");
    /// for day in client.body_battery(start, end).await? {
    ///     println!("{:?}: +{:?} / -{:?}", day.date, day.charged, day.drained);
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub async fn body_battery(
        &self,
        start: NaiveDate,
        end: NaiveDate,
    ) -> Result<Vec<BodyBatteryDailyReport>> {
        self.get(
            "/wellness-service/wellness/bodyBattery/reports/daily",
            &[
                ("startDate", start.to_string()),
                ("endDate", end.to_string()),
            ],
        )
        .await
    }

    /// Returns blood oxygen saturation (SpO2) readings and acclimation data for a
    /// day.
    ///
    /// # Errors
    ///
    /// See [`Error`](crate::Error).
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # async fn example(client: garmin_rs::Client) -> garmin_rs::Result<()> {
    /// use garmin_rs::chrono::NaiveDate;
    ///
    /// let date = NaiveDate::from_ymd_opt(2024, 3, 15).expect("valid date");
    /// let spo2 = client.daily_spo2(date).await?;
    /// println!("average {:?}%, lowest {:?}%", spo2.average_spo2, spo2.lowest_spo2);
    /// # Ok(())
    /// # }
    /// ```
    pub async fn daily_spo2(&self, date: NaiveDate) -> Result<DailySpo2> {
        self.get(
            &format!("/wellness-service/wellness/daily/spo2acclimation/{date}"),
            &[],
        )
        .await
    }

    /// Returns wellness activity summaries, such as health monitoring sessions,
    /// from `start` to `end` (inclusive).
    ///
    /// # Errors
    ///
    /// See [`Error`](crate::Error).
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # async fn example(client: garmin_rs::Client) -> garmin_rs::Result<()> {
    /// use garmin_rs::chrono::NaiveDate;
    ///
    /// let start = NaiveDate::from_ymd_opt(2024, 3, 1).expect("valid date");
    /// let end = NaiveDate::from_ymd_opt(2024, 3, 31).expect("valid date");
    /// for activity in client.wellness_activities(start, end).await? {
    ///     println!("{:?} at {:?}", activity.activity_name, activity.start_timestamp_local);
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub async fn wellness_activities(
        &self,
        start: NaiveDate,
        end: NaiveDate,
    ) -> Result<Vec<WellnessActivitySummary>> {
        self.get(
            &format!("/wellnessactivity-service/activity/summary/range/{start}/{end}"),
            &[],
        )
        .await
    }

    // --------------------------------------------------------------------- Weight

    /// Returns weight measurements from `start` to `end` (inclusive), with the
    /// latest measurement and every measurement for each day, plus the average
    /// over the range.
    ///
    /// # Errors
    ///
    /// See [`Error`](crate::Error).
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # async fn example(client: garmin_rs::Client) -> garmin_rs::Result<()> {
    /// use garmin_rs::chrono::NaiveDate;
    ///
    /// let start = NaiveDate::from_ymd_opt(2024, 1, 1).expect("valid date");
    /// let end = NaiveDate::from_ymd_opt(2024, 3, 31).expect("valid date");
    /// let range = client.weight_range(start, end).await?;
    /// for day in range.daily_weight_summaries.unwrap_or_default() {
    ///     // Weights are in grams.
    ///     let grams = day.latest_weight.and_then(|weight| weight.weight);
    ///     println!("{:?}: {:?} kg", day.summary_date, grams.map(|g| g / 1000.0));
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub async fn weight_range(&self, start: NaiveDate, end: NaiveDate) -> Result<WeightRange> {
        self.get(
            &format!("/weight-service/weight/range/{start}/{end}"),
            &[("includeAll", "true".to_owned())],
        )
        .await
    }

    /// Returns every weight measurement from `start` to `end` (inclusive).
    ///
    /// If this endpoint returns HTTP 400 for your account, use
    /// [`weight_range`](Self::weight_range) instead: its
    /// [`all_weight_metrics`](crate::models::DailyWeightSummary::all_weight_metrics)
    /// contain the same measurements.
    ///
    /// # Errors
    ///
    /// See [`Error`](crate::Error).
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # async fn example(client: garmin_rs::Client) -> garmin_rs::Result<()> {
    /// use garmin_rs::chrono::NaiveDate;
    ///
    /// let start = NaiveDate::from_ymd_opt(2024, 3, 1).expect("valid date");
    /// let end = NaiveDate::from_ymd_opt(2024, 3, 31).expect("valid date");
    /// for measurement in client.weigh_ins(start, end).await? {
    ///     println!("{:?}: {:?} g", measurement.calendar_date, measurement.weight);
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub async fn weigh_ins(
        &self,
        start: NaiveDate,
        end: NaiveDate,
    ) -> Result<Vec<WeightMeasurement>> {
        self.get(&format!("/weight-service/weight/all/{start}/{end}"), &[])
            .await
    }

    /// Returns the weight goals and goal ranges in effect from `start` to `end`
    /// (inclusive).
    ///
    /// # Errors
    ///
    /// Returns [`Error::Api`](crate::Error::Api) with status `400` if the range is
    /// invalid. See [`Error`](crate::Error) for other failures.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # async fn example(client: garmin_rs::Client) -> garmin_rs::Result<()> {
    /// use garmin_rs::chrono::NaiveDate;
    ///
    /// let start = NaiveDate::from_ymd_opt(2024, 1, 1).expect("valid date");
    /// let end = NaiveDate::from_ymd_opt(2024, 12, 31).expect("valid date");
    /// let goals = client.weight_goals(start, end).await?;
    /// for goal in goals.user_goals.unwrap_or_default() {
    ///     println!("{:?}: {:?}", goal.goal_name, goal.goal_value);
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub async fn weight_goals(&self, start: NaiveDate, end: NaiveDate) -> Result<UserGoalsRange> {
        self.get(
            &format!("/goal-service/goal/user/effective/weightgoal/{start}/{end}"),
            &[],
        )
        .await
    }

    // ------------------------------------------------------------------ Nutrition

    /// Returns the food log for a day: nutrition goals, nutrients consumed, logged
    /// foods, and per-meal breakdowns.
    ///
    /// # Errors
    ///
    /// See [`Error`](crate::Error).
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # async fn example(client: garmin_rs::Client) -> garmin_rs::Result<()> {
    /// use garmin_rs::chrono::NaiveDate;
    ///
    /// let date = NaiveDate::from_ymd_opt(2024, 3, 15).expect("valid date");
    /// let log = client.nutrition(date).await?;
    /// for food in log.logged_foods_with_serving_sizes.unwrap_or_default() {
    ///     println!("{:?}", food.food_meta_data.and_then(|meta| meta.food_name));
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub async fn nutrition(&self, date: NaiveDate) -> Result<DailyNutritionSummary> {
        self.get(&format!("/nutrition-service/food/logs/{date}"), &[])
            .await
    }

    // ------------------------------------------------------------ Menstrual cycle

    /// Returns a summary of the menstrual cycle that includes `date`.
    ///
    /// Returns `Ok(None)` if the user does not track their cycle or there is no
    /// cycle data for that date.
    ///
    /// # Errors
    ///
    /// See [`Error`](crate::Error).
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # async fn example(client: garmin_rs::Client) -> garmin_rs::Result<()> {
    /// use garmin_rs::chrono::NaiveDate;
    ///
    /// let date = NaiveDate::from_ymd_opt(2024, 3, 15).expect("valid date");
    /// if let Some(cycle) = client.menstrual_cycle_summary(date).await? {
    ///     println!("day {:?} of the cycle", cycle.day_in_cycle);
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub async fn menstrual_cycle_summary(
        &self,
        date: NaiveDate,
    ) -> Result<Option<MenstrualCycleSummary>> {
        self.get_optional(
            &format!("/periodichealth-service/menstrualcycle/summary/{date}"),
            &[],
        )
        .await
    }

    /// Returns detailed menstrual cycle information for `date`: the user's logged
    /// symptoms, flow, and mood, the cycle summary, and pregnancy weight goals.
    ///
    /// `today` is the current date from the user's point of view; Garmin uses it as
    /// the reference point for predictions.
    ///
    /// Returns `Ok(None)` if the user does not track their cycle or there is no
    /// cycle data for that date.
    ///
    /// # Errors
    ///
    /// See [`Error`](crate::Error).
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # async fn example(client: garmin_rs::Client) -> garmin_rs::Result<()> {
    /// use garmin_rs::chrono::NaiveDate;
    ///
    /// let today = NaiveDate::from_ymd_opt(2024, 3, 15).expect("valid date");
    /// if let Some(day) = client.menstrual_cycle_day(today, today).await? {
    ///     println!("{:?}", day.day_log);
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub async fn menstrual_cycle_day(
        &self,
        date: NaiveDate,
        today: NaiveDate,
    ) -> Result<Option<DetailedMenstrualCycleDay>> {
        self.get_optional(
            &format!("/periodichealth-service/menstrualcycle/dayview/{date}"),
            &[("todayDate", today.to_string())],
        )
        .await
    }

    // ------------------------------------------------------------ Fitness Age, user

    /// Returns the latest Fitness Age as of `date`, with the components (such as
    /// resting heart rate and BMI) that contributed to it.
    ///
    /// # Errors
    ///
    /// See [`Error`](crate::Error).
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # async fn example(client: garmin_rs::Client) -> garmin_rs::Result<()> {
    /// use garmin_rs::chrono::NaiveDate;
    ///
    /// let date = NaiveDate::from_ymd_opt(2024, 3, 15).expect("valid date");
    /// let fitness_age = client.fitness_age(date).await?;
    /// println!(
    ///     "fitness age {:?} (actual age {:?})",
    ///     fitness_age.fitness_age, fitness_age.chronological_age,
    /// );
    /// # Ok(())
    /// # }
    /// ```
    pub async fn fitness_age(&self, date: NaiveDate) -> Result<FitnessAge> {
        self.get(&format!("/fitnessage-service/fitnessage/v2/{date}"), &[])
            .await
    }

    /// Returns the user's profile settings, such as display name, locale,
    /// measurement system, and time zone.
    ///
    /// # Errors
    ///
    /// See [`Error`](crate::Error).
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # async fn example(client: garmin_rs::Client) -> garmin_rs::Result<()> {
    /// let settings = client.user_settings().await?;
    /// println!("{:?} uses {:?} units", settings.display_name, settings.measurement_system);
    /// # Ok(())
    /// # }
    /// ```
    pub async fn user_settings(&self) -> Result<UserSettings> {
        self.get("/userprofile-service/userprofile/settings", &[])
            .await
    }
}
