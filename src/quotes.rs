use std::{
    collections::{BTreeMap, HashMap},
    error::Error,
    io::Error as IoError,
};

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
mod language;
mod pdf;

pub(crate) use language::PdfLanguage;
pub(crate) use pdf::render_pdf;

pub use admin::{
    AdminQuoteListItem, RecipientView, delete, edit_form, list as admin_list, recipient, save,
    toggle_visibility,
};
pub use form::{QuoteForm, QuoteFormSection};
pub(crate) use form::{is_discord_id, split_recipient};

type QuoteResult<T> = Result<T, Box<dyn Error + Send + Sync>>;
type SectionRow = (String, String, i32, Option<i32>, i64, Option<i32>);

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
    pub deposit: Option<String>,
    pub balance: Option<String>,
    pub recurring_totals: Vec<RecurringTotal>,
}

pub struct QuoteSection {
    pub number: usize,
    pub title: String,
    pub description: String,
    pub estimate: Option<QuoteEstimate>,
    pub price: String,
    pub billing: Option<BillingCycle>,
}

#[derive(Clone, Copy, serde::Serialize)]
pub struct BillingCycle(i32);

impl BillingCycle {
    pub(crate) fn suffix(self) -> String {
        match self.0 {
            1 => "/m".into(),
            12 => "/y".into(),
            months if months % 12 == 0 => format!("/{}y", months / 12),
            months => format!("/{months}m"),
        }
    }

    pub(crate) fn label(self) -> String {
        language::ENGLISH.billing.label(self)
    }
}

#[derive(serde::Serialize)]
pub struct RecurringTotal {
    pub price: String,
    #[serde(rename = "billing_months")]
    pub billing: BillingCycle,
}

pub struct QuoteEstimate {
    minimum: i32,
    maximum: Option<i32>,
}

impl QuoteEstimate {
    pub(crate) fn label(&self) -> String {
        self.format(language::ENGLISH.from)
    }

    fn format(&self, from: &str) -> String {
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
                    (
                        quotes::deposit_percent,
                        quotes::deposit_cents,
                        quotes::deposit_rounding,
                    ),
                ))
                .load::<(
                    String,
                    String,
                    String,
                    Option<String>,
                    i64,
                    (Option<i32>, Option<i64>, Option<i32>),
                )>(connection)?;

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
                        quote_sections::billing_months,
                    ),
                ))
                .load::<(String, SectionRow)>(connection)?
            {
                sections.entry(id).or_default().push(section);
            }

            rows.into_iter()
                .map(
                    |(id, title, description, recipient_name, updated_at, deposit)| {
                        let rows = sections.get(&id).map_or(&[][..], Vec::as_slice);
                        Ok(QuoteListItem {
                            reference: reference(
                                &id,
                                &user_id,
                                recipient_name.as_deref(),
                                &title,
                                &description,
                                rows,
                                deposit,
                            )?,
                            id,
                            title,
                            description,
                            updated_at: date(updated_at),
                        })
                    },
                )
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
                    quotes::deposit_percent,
                    quotes::deposit_cents,
                    quotes::deposit_rounding,
                ))
                .first::<(
                    Option<String>,
                    Option<String>,
                    Option<String>,
                    String,
                    String,
                    i64,
                    i64,
                    Option<i32>,
                    Option<i64>,
                    Option<i32>,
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
                deposit_percent,
                deposit_cents,
                deposit_rounding,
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
                (deposit_percent, deposit_cents, deposit_rounding),
            )?;
            let (total_cents, recurring_totals) = quote_totals(&rows)?;
            let deposit_cents = deposit_amount(
                total_cents,
                deposit_percent,
                deposit_cents,
                deposit_rounding,
            )
            .map(i64::try_from)
            .transpose()?;
            let sections = rows
                .into_iter()
                .enumerate()
                .map(
                    |(
                        index,
                        (title, description, minimum, maximum, price_cents, billing_months),
                    )| QuoteSection {
                        number: index + 1,
                        title,
                        description,
                        estimate: estimate(minimum, maximum),
                        price: price(price_cents),
                        billing: billing_months.map(BillingCycle),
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
                deposit: deposit_cents.map(|cents| {
                    match deposit_percent.filter(|_| deposit_rounding.is_none()) {
                        Some(percent) => format!("{} ({percent}%)", price(cents)),
                        None => price(cents),
                    }
                }),
                balance: deposit_cents.map(|cents| price(total_cents - cents)),
                recurring_totals,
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
            quote_sections::billing_months,
        ))
        .load(connection)
}

fn quote_totals(sections: &[SectionRow]) -> Result<(i64, Vec<RecurringTotal>), IoError> {
    let mut totals = BTreeMap::<Option<i32>, i64>::new();
    for row in sections {
        let total = totals.entry(row.5).or_default();
        *total = total
            .checked_add(row.4)
            .ok_or_else(|| IoError::other("quote total overflow"))?;
    }
    let one_time = totals.remove(&None).unwrap_or_default();
    let recurring = totals
        .into_iter()
        .filter_map(|(months, cents)| {
            months.map(|months| RecurringTotal {
                price: price(cents),
                billing: BillingCycle(months),
            })
        })
        .collect();
    Ok((one_time, recurring))
}

fn deposit_amount(
    total: i64,
    percent: Option<i32>,
    fixed_cents: Option<i64>,
    rounding_euros: Option<i32>,
) -> Option<i128> {
    let cents = match (percent, fixed_cents) {
        (Some(percent), _) => (i128::from(total) * i128::from(percent) + 50) / 100,
        (_, Some(cents)) => i128::from(cents),
        _ => return None,
    };
    Some(match rounding_euros {
        Some(euros) => {
            let increment = i128::from(euros) * 100;
            ((cents + increment / 2) / increment) * increment
        }
        None => cents,
    })
}

fn reference(
    id: &str,
    recipient_id: &str,
    recipient_name: Option<&str>,
    title: &str,
    description: &str,
    sections: &[SectionRow],
    deposit: (Option<i32>, Option<i64>, Option<i32>),
) -> Result<String, serde_json::Error> {
    // Keep this tuple stable so an unchanged document retains its reference across deployments.
    let content = if deposit.2.is_some() {
        serde_json::to_vec(&(
            "quote-v5",
            recipient_id,
            recipient_name,
            title,
            description,
            sections,
            deposit,
        ))?
    } else if (deposit.0, deposit.1) != (None, None) {
        serde_json::to_vec(&(
            "quote-v4",
            recipient_id,
            recipient_name,
            title,
            description,
            sections,
            (deposit.0, deposit.1),
        ))?
    } else if sections.iter().any(|row| row.5.is_some()) {
        serde_json::to_vec(&(
            "quote-v3",
            recipient_id,
            recipient_name,
            title,
            description,
            sections,
        ))?
    } else {
        let sections: Vec<_> = sections
            .iter()
            .map(|row| (&row.0, &row.1, row.2, row.3, row.4))
            .collect();
        match recipient_name {
            Some(name) => {
                serde_json::to_vec(&("quote-v2", recipient_id, name, title, description, sections))?
            }
            None => serde_json::to_vec(&("quote-v1", recipient_id, title, description, sections))?,
        }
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
