//! UTC timestamps in the two text formats the site uses: the database's
//! `2026-07-18 09:30:00.000000` and the API's `2026-07-18T09:30:00Z`.

use chrono::{DateTime, Duration, NaiveDateTime, SubsecRound, Utc};
use rusqlite::ToSql;
use rusqlite::types::{FromSql, FromSqlError, FromSqlResult, ToSqlOutput, ValueRef};
use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error as _};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Ts(pub DateTime<Utc>);

impl Ts {
    pub fn now() -> Self {
        Ts(Utc::now().trunc_subsecs(6))
    }

    pub fn plus(self, duration: Duration) -> Self {
        Ts(self.0 + duration)
    }

    pub fn minus(self, duration: Duration) -> Self {
        Ts(self.0 - duration)
    }

    /// Accepts only times that say which timezone they are in.
    pub fn parse_iso(text: &str) -> Option<Self> {
        DateTime::parse_from_rfc3339(text.trim()).ok().map(|value| Ts(value.with_timezone(&Utc).trunc_subsecs(6)))
    }

    pub fn iso(self) -> String {
        let format =
            if self.0.timestamp_subsec_micros() == 0 { "%Y-%m-%dT%H:%M:%SZ" } else { "%Y-%m-%dT%H:%M:%S%.6fZ" };
        self.0.format(format).to_string()
    }

    pub fn date(self) -> String {
        self.0.format("%Y-%m-%d").to_string()
    }

    /// The day it is in China, whose dates the site shows.
    pub fn local_date(self) -> String {
        self.plus(Duration::hours(8)).date()
    }

    pub fn database(self) -> String {
        self.0.format("%Y-%m-%d %H:%M:%S%.6f").to_string()
    }
}

impl ToSql for Ts {
    fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
        Ok(self.database().into())
    }
}

impl FromSql for Ts {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        let text = value.as_str()?;
        NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M:%S%.f")
            .map(|value| Ts(value.and_utc()))
            .map_err(|error| FromSqlError::Other(Box::new(error)))
    }
}

impl Serialize for Ts {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.iso())
    }
}

impl<'de> Deserialize<'de> for Ts {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Ts::parse_iso(&text).ok_or_else(|| D::Error::custom("must be an ISO 8601 time with a timezone"))
    }
}
