use std::{fmt, str::FromStr};

use diesel::{
    deserialize::{self, FromSql},
    pg::{Pg, PgValue},
    serialize::{self, Output, ToSql},
    sql_types::BigInt,
};
use serde::{Deserialize, Deserializer, Serialize, Serializer, de};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, diesel::AsExpression, diesel::FromSqlRow)]
#[diesel(sql_type = BigInt)]
pub struct Tsid(i64);

impl Tsid {
    pub fn from_i64(value: i64) -> Self {
        Self(value)
    }

    pub fn as_i64(self) -> i64 {
        self.0
    }
}

impl fmt::Display for Tsid {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

impl FromStr for Tsid {
    type Err = std::num::ParseIntError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        value.parse().map(Self)
    }
}

impl Serialize for Tsid {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&self.0.to_string())
    }
}

impl<'de> Deserialize<'de> for Tsid {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        value.parse().map_err(de::Error::custom)
    }
}

impl ToSql<BigInt, Pg> for Tsid {
    fn to_sql<'b>(&'b self, output: &mut Output<'b, '_, Pg>) -> serialize::Result {
        <i64 as ToSql<BigInt, Pg>>::to_sql(&self.0, output)
    }
}

impl FromSql<BigInt, Pg> for Tsid {
    fn from_sql(value: PgValue<'_>) -> deserialize::Result<Self> {
        i64::from_sql(value).map(Self)
    }
}

#[cfg(test)]
mod tests {
    use super::Tsid;

    #[test]
    fn serializes_tsid_as_a_decimal_string() {
        let value = Tsid::from_i64(1_234_567_890_123);
        assert_eq!(serde_json::to_string(&value).unwrap(), "\"1234567890123\"");
        assert_eq!(
            serde_json::from_str::<Tsid>("\"1234567890123\"").unwrap(),
            value
        );
    }

    #[test]
    fn rejects_non_string_tsid_values() {
        assert!(serde_json::from_str::<Tsid>("123").is_err());
    }
}
