//! Dates, times and timestamps on their way into and out of PostgreSQL.
//!
//! sqlx cannot encode or decode jiff's types itself, and neither crate may
//! implement the other's traits here. jiff-sqlx bridges the gap with wrapper
//! types (`jiff_sqlx::Date` and friends) that carry the sqlx traits. The rest
//! of the backend keeps working with jiff's own types: values are wrapped only
//! where a query binds them, and unwrapped where a row is decoded.
//!
//! * Binding: `.bind(date.to_sql())`. [`ToSql`] also covers `Option`s,
//!   slices and vectors, so the call looks the same for every shape.
//! * Decoding a `FromRow` field: `#[sqlx(try_from = "jiff_sqlx::Date")]`, or
//!   `#[sqlx(try_from = "Nullable<jiff_sqlx::Date>")]` for an `Option` field.
//! * Decoding a tuple, a scalar or a list of them: wrap the fetched result in
//!   [`from_sql`]. The type the caller expects (a return type, a `let`
//!   annotation) decides which wrapper types the query decodes.

use sqlx::decode::Decode;
use sqlx::error::BoxDynError;
use sqlx::postgres::{PgTypeInfo, PgValueRef, Postgres};
use sqlx::types::Type;

/// Converts a jiff value into the wrapper type sqlx can bind.
pub trait ToSql {
    /// The type the query binds.
    type Sql;

    /// The value in the form a query binds.
    fn to_sql(&self) -> Self::Sql;
}

impl ToSql for jiff::civil::Date {
    type Sql = jiff_sqlx::Date;

    fn to_sql(&self) -> jiff_sqlx::Date {
        jiff_sqlx::Date::from(*self)
    }
}

impl ToSql for jiff::civil::Time {
    type Sql = jiff_sqlx::Time;

    fn to_sql(&self) -> jiff_sqlx::Time {
        jiff_sqlx::Time::from(*self)
    }
}

impl ToSql for jiff::Timestamp {
    type Sql = jiff_sqlx::Timestamp;

    fn to_sql(&self) -> jiff_sqlx::Timestamp {
        jiff_sqlx::Timestamp::from(*self)
    }
}

/// A missing value binds as SQL `NULL`.
impl<T: ToSql> ToSql for Option<T> {
    type Sql = Option<T::Sql>;

    fn to_sql(&self) -> Option<T::Sql> {
        self.as_ref().map(ToSql::to_sql)
    }
}

/// A list binds as a PostgreSQL array (`= ANY($1)`). A `Vec` reaches this
/// through method-call auto-deref.
impl<T: ToSql> ToSql for [T] {
    type Sql = Vec<T::Sql>;

    fn to_sql(&self) -> Vec<T::Sql> {
        self.iter().map(ToSql::to_sql).collect()
    }
}

/// Decodes a nullable column through a jiff-sqlx wrapper type.
///
/// A `FromRow` field of type `Option<jiff::civil::Date>` cannot name
/// `Option<jiff_sqlx::Date>` in `try_from`, because the conversion between
/// those two options could only be written by one of the crates that define
/// them. This local type is what makes the conversion possible here.
pub struct Nullable<T>(Option<T>);

impl<T: Type<Postgres>> Type<Postgres> for Nullable<T> {
    fn type_info() -> PgTypeInfo {
        T::type_info()
    }

    fn compatible(ty: &PgTypeInfo) -> bool {
        T::compatible(ty)
    }
}

impl<'r, T: Decode<'r, Postgres>> Decode<'r, Postgres> for Nullable<T> {
    fn decode(value: PgValueRef<'r>) -> Result<Self, BoxDynError> {
        <Option<T> as Decode<'r, Postgres>>::decode(value).map(Nullable)
    }
}

macro_rules! nullable_into_jiff {
    ($($wrapper:ty => $jiff:ty),* $(,)?) => {$(
        impl From<Nullable<$wrapper>> for Option<$jiff> {
            fn from(value: Nullable<$wrapper>) -> Self {
                value.0.map(<$jiff>::from)
            }
        }
    )*};
}

nullable_into_jiff!(
    jiff_sqlx::Date => jiff::civil::Date,
    jiff_sqlx::Time => jiff::civil::Time,
    jiff_sqlx::Timestamp => jiff::Timestamp,
);

/// A decoded value whose jiff types were read through jiff-sqlx wrappers.
///
/// Implemented for jiff's dates, times and timestamps, for the plain column
/// types they share rows with (which convert to themselves), and for options,
/// vectors and tuples of those.
pub trait FromSql: Sized {
    /// The type the query decodes.
    type Sql;

    /// The decoded value with jiff's own types.
    fn from_sql(sql: Self::Sql) -> Self;
}

/// Converts a fetched row, list of rows or scalar into jiff's types:
/// `let days: Vec<(i64, Date)> = from_sql(query.fetch_all(pool).await?);`
pub fn from_sql<T: FromSql>(sql: T::Sql) -> T {
    T::from_sql(sql)
}

macro_rules! from_sql_via_wrapper {
    ($($jiff:ty => $wrapper:ty),* $(,)?) => {$(
        impl FromSql for $jiff {
            type Sql = $wrapper;

            fn from_sql(sql: $wrapper) -> Self {
                sql.to_jiff()
            }
        }
    )*};
}

from_sql_via_wrapper!(
    jiff::civil::Date => jiff_sqlx::Date,
    jiff::civil::Time => jiff_sqlx::Time,
    jiff::Timestamp => jiff_sqlx::Timestamp,
);

macro_rules! from_sql_unchanged {
    ($($plain:ty),* $(,)?) => {$(
        impl FromSql for $plain {
            type Sql = $plain;

            fn from_sql(sql: $plain) -> Self {
                sql
            }
        }
    )*};
}

from_sql_unchanged!(bool, i16, i32, i64, f64, String);

impl<T: FromSql> FromSql for Option<T> {
    type Sql = Option<T::Sql>;

    fn from_sql(sql: Option<T::Sql>) -> Self {
        sql.map(T::from_sql)
    }
}

impl<T: FromSql> FromSql for Vec<T> {
    type Sql = Vec<T::Sql>;

    fn from_sql(sql: Vec<T::Sql>) -> Self {
        sql.into_iter().map(T::from_sql).collect()
    }
}

macro_rules! from_sql_tuple {
    ($($name:ident),+) => {
        impl<$($name: FromSql),+> FromSql for ($($name,)+) {
            type Sql = ($($name::Sql,)+);

            #[allow(non_snake_case)]
            fn from_sql(sql: Self::Sql) -> Self {
                let ($($name,)+) = sql;
                ($($name::from_sql($name),)+)
            }
        }
    };
}

from_sql_tuple!(A);
from_sql_tuple!(A, B);
from_sql_tuple!(A, B, C);
from_sql_tuple!(A, B, C, D);
from_sql_tuple!(A, B, C, D, E);
from_sql_tuple!(A, B, C, D, E, F);
from_sql_tuple!(A, B, C, D, E, F, G);
from_sql_tuple!(A, B, C, D, E, F, G, H);
from_sql_tuple!(A, B, C, D, E, F, G, H, I);
from_sql_tuple!(A, B, C, D, E, F, G, H, I, J);
from_sql_tuple!(A, B, C, D, E, F, G, H, I, J, K);
from_sql_tuple!(A, B, C, D, E, F, G, H, I, J, K, L);
