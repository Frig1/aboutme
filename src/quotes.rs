use std::{collections::HashMap, error::Error, io::Error as IoError};

use diesel::{
    Connection, ExpressionMethods, NullableExpressionMethods, OptionalExtension, QueryDsl,
    RunQueryDsl,
};
use sha2::{Digest, Sha256};
use time::OffsetDateTime;

use crate::{
    auth::{self, Auth},
    schema::{quote_sections, quotes, users},
};

mod admin;
mod form;
mod pdf;

pub(crate) use pdf::{PdfLanguage, render_pdf};

pub use admin::{
    AdminQuoteListItem, RecipientView, delete, edit_form, list as admin_list, recipient, save,
    toggle_visibility,
};
pub use form::{QuoteForm, QuoteFormSection};
pub(crate) use form::{is_discord_id, split_recipient};

type QuoteResult<T> = Result<T, Box<dyn Error + Send + Sync>>;
type SectionRow = (String, String, i32, Option<i32>, i64);

pub struct QuoteListItem {
    pub id: String,
    pub reference: String,
    pub title: String,
    pub description: String,
    pub updated_at: String,
}

pub struct QuoteDocument {
    pub recipient_name: String,
    pub reference: String,
    pub title: String,
    pub description: String,
    pub created_at: String,
    pub updated_at: String,
    pub sections: Vec<QuoteSection>,
    pub total: String,
}

pub struct QuoteSection {
    pub number: usize,
    pub title: String,
    pub description: String,
    pub estimate: Option<QuoteEstimate>,
    pub price: String,
}

pub struct QuoteEstimate {
    minimum: i32,
    maximum: Option<i32>,
}

impl QuoteEstimate {
    pub(crate) fn format(&self, from: &str) -> String {
        match self.maximum {
            Some(maximum) if maximum > self.minimum => {
                format!("{}–{}", duration(self.minimum), duration(maximum))
            }
            Some(_) => duration(self.minimum),
            None => format!("{from} {}", duration(self.minimum)),
        }
    }
}

impl QuoteDocument {
    pub(crate) fn has_estimates(&self) -> bool {
        self.sections
            .iter()
            .any(|section| section.estimate.is_some())
    }
}

pub async fn list(auth: &Auth, user_id: String) -> QuoteResult<Vec<QuoteListItem>> {
    let pool = auth.pool();
    tokio::task::spawn_blocking(move || -> QuoteResult<Vec<QuoteListItem>> {
        let mut connection = auth::connection(&pool)?;
        connection.transaction(|connection| {
            let rows = quotes::table
                .filter(quotes::user_id.eq(&user_id))
                .filter(quotes::is_visible.eq(true))
                .order((quotes::updated_at.desc(), quotes::id.desc()))
                .select((
                    quotes::id,
                    quotes::title,
                    quotes::description,
                    quotes::recipient_name,
                    quotes::updated_at,
                ))
                .load::<(String, String, String, Option<String>, i64)>(connection)?;

            let mut sections = HashMap::<String, Vec<SectionRow>>::new();
            for (id, section) in quote_sections::table
                .inner_join(quotes::table)
                .filter(quotes::user_id.eq(&user_id))
                .filter(quotes::is_visible.eq(true))
                .order(quote_sections::position.asc())
                .select((
                    quote_sections::quote_id,
                    (
                        quote_sections::title,
                        quote_sections::description,
                        quote_sections::estimate_min_minutes,
                        quote_sections::estimate_max_minutes,
                        quote_sections::price_cents,
                    ),
                ))
                .load::<(String, SectionRow)>(connection)?
            {
                sections.entry(id).or_default().push(section);
            }

            rows.into_iter()
                .map(|(id, title, description, recipient_name, updated_at)| {
                    let rows = sections.get(&id).map_or(&[][..], Vec::as_slice);
                    Ok(QuoteListItem {
                        reference: reference(
                            &id,
                            &user_id,
                            recipient_name.as_deref(),
                            &title,
                            &description,
                            rows,
                        )?,
                        id,
                        title,
                        description,
                        updated_at: date(updated_at),
                    })
                })
                .collect()
        })
    })
    .await?
}

pub async fn detail(
    auth: &Auth,
    user_id: String,
    quote_id: String,
) -> QuoteResult<Option<QuoteDocument>> {
    load_document(auth, quote_id, Some(user_id)).await
}

pub(crate) async fn admin_preview(
    auth: &Auth,
    quote_id: String,
) -> QuoteResult<Option<QuoteDocument>> {
    load_document(auth, quote_id, None).await
}

async fn load_document(
    auth: &Auth,
    quote_id: String,
    recipient_id: Option<String>,
) -> QuoteResult<Option<QuoteDocument>> {
    let pool = auth.pool();
    tokio::task::spawn_blocking(move || -> QuoteResult<Option<QuoteDocument>> {
        let mut connection = auth::connection(&pool)?;
        connection.transaction(|connection| {
            let mut query = quotes::table
                .left_join(users::table)
                .filter(quotes::id.eq(&quote_id))
                .into_boxed();
            if let Some(recipient_id) = recipient_id {
                query = query
                    .filter(quotes::user_id.eq(recipient_id))
                    .filter(quotes::is_visible.eq(true));
            }
            let quote = query
                .select((
                    quotes::user_id,
                    users::display_name.nullable(),
                    quotes::recipient_name,
                    quotes::title,
                    quotes::description,
                    quotes::created_at,
                    quotes::updated_at,
                ))
                .first::<(
                    Option<String>,
                    Option<String>,
                    Option<String>,
                    String,
                    String,
                    i64,
                    i64,
                )>(connection)
                .optional()?;
            let Some((
                user_id,
                display_name,
                recipient_name,
                title,
                description,
                created_at,
                updated_at,
            )) = quote
            else {
                return Ok(None);
            };
            let rows = section_rows(connection, &quote_id)?;
            let reference = reference(
                &quote_id,
                user_id.as_deref().unwrap_or_default(),
                recipient_name.as_deref(),
                &title,
                &description,
                &rows,
            )?;
            let total_cents = rows.iter().try_fold(0_i64, |total, row| {
                total
                    .checked_add(row.4)
                    .ok_or_else(|| IoError::other("quote total overflow"))
            })?;
            let sections = rows
                .into_iter()
                .enumerate()
                .map(
                    |(index, (title, description, minimum, maximum, price_cents))| QuoteSection {
                        number: index + 1,
                        title,
                        description,
                        estimate: estimate(minimum, maximum),
                        price: price(price_cents),
                    },
                )
                .collect();

            Ok(Some(QuoteDocument {
                recipient_name: recipient_name.or(display_name).unwrap_or_default(),
                reference,
                title,
                description,
                created_at: date(created_at),
                updated_at: date(updated_at),
                sections,
                total: price(total_cents),
            }))
        })
    })
    .await?
}

fn section_rows(
    connection: &mut diesel::SqliteConnection,
    quote_id: &str,
) -> Result<Vec<SectionRow>, diesel::result::Error> {
    quote_sections::table
        .filter(quote_sections::quote_id.eq(quote_id))
        .order(quote_sections::position.asc())
        .select((
            quote_sections::title,
            quote_sections::description,
            quote_sections::estimate_min_minutes,
            quote_sections::estimate_max_minutes,
            quote_sections::price_cents,
        ))
        .load(connection)
}

fn reference(
    id: &str,
    recipient_id: &str,
    recipient_name: Option<&str>,
    title: &str,
    description: &str,
    sections: &[SectionRow],
) -> Result<String, serde_json::Error> {
    // Keep this tuple stable so an unchanged document retains its reference across deployments.
    let content = match recipient_name {
        Some(name) => {
            serde_json::to_vec(&("quote-v2", recipient_id, name, title, description, sections))?
        }
        None => serde_json::to_vec(&("quote-v1", recipient_id, title, description, sections))?,
    };
    let identity = base32_prefix(Sha256::digest(id.as_bytes()).into());
    let version = base32_prefix(Sha256::digest(content).into());
    Ok(format!("QUO-{identity}{version}"))
}

fn base32_prefix(digest: [u8; 32]) -> String {
    const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
    let [a, b, c, d, ..] = digest;
    let bits = u32::from_be_bytes([a, b, c, d]);
    [27, 22, 17, 12]
        .into_iter()
        .map(|shift| char::from(ALPHABET[((bits >> shift) & 31) as usize]))
        .collect()
}

fn date(timestamp: i64) -> String {
    OffsetDateTime::from_unix_timestamp(timestamp)
        .map(|value| {
            let date = value.date();
            format!(
                "{:02}.{:02}.{}",
                date.day(),
                date.month() as u8,
                date.year()
            )
        })
        .unwrap_or_else(|_| "—".into())
}

fn has_estimate(minimum: i32, maximum: Option<i32>) -> bool {
    minimum > 0 || maximum.is_some_and(|value| value > 0)
}

fn estimate(minimum: i32, maximum: Option<i32>) -> Option<QuoteEstimate> {
    has_estimate(minimum, maximum).then_some(QuoteEstimate { minimum, maximum })
}

fn duration(minutes: i32) -> String {
    match (minutes / 60, minutes % 60) {
        (0, minutes) => format!("{minutes} min"),
        (hours, 0) => format!("{hours} h"),
        (hours, minutes) => format!("{hours} h {minutes} min"),
    }
}

fn price(cents: i64) -> String {
    format!("€ {},{:02}", cents / 100, cents % 100)
}
