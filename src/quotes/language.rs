use serde::Deserialize;

use super::BillingCycle;

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum PdfLanguage {
    #[default]
    En,
    It,
}

impl PdfLanguage {
    pub(crate) fn code(self) -> &'static str {
        self.labels().code
    }

    pub(super) fn labels(self) -> &'static QuoteLabels {
        match self {
            Self::En => &ENGLISH,
            Self::It => &ITALIAN,
        }
    }
}

pub(super) struct QuoteLabels {
    code: &'static str,
    pub quote: &'static str,
    pub recipient: &'static str,
    pub created: &'static str,
    pub updated: &'static str,
    pub scope: &'static str,
    pub estimate_amount: &'static str,
    pub amount: &'static str,
    pub total: &'static str,
    pub deposit: &'static str,
    pub balance: &'static str,
    pub from: &'static str,
    pub billing: BillingLabels,
}

pub(super) struct BillingLabels {
    monthly: &'static str,
    yearly: &'static str,
    every_months: &'static str,
    every_years: &'static str,
    total_monthly: &'static str,
    total_yearly: &'static str,
}

impl BillingLabels {
    pub(super) fn label(&self, cycle: BillingCycle) -> String {
        match cycle.0 {
            1 => self.monthly.into(),
            12 => self.yearly.into(),
            months if months % 12 == 0 => {
                self.every_years.replace("{n}", &(months / 12).to_string())
            }
            months => self.every_months.replace("{n}", &months.to_string()),
        }
    }

    pub(super) fn total_label(&self, cycle: BillingCycle) -> String {
        match cycle.0 {
            1 => self.total_monthly.into(),
            12 => self.total_yearly.into(),
            _ => self.label(cycle),
        }
    }
}

pub(super) const ENGLISH: QuoteLabels = QuoteLabels {
    code: "en",
    quote: "QUOTE",
    recipient: "Recipient",
    created: "Created",
    updated: "Updated",
    scope: "Scope of work",
    estimate_amount: "Estimate · Amount",
    amount: "Amount",
    total: "Quote total",
    deposit: "Deposit",
    balance: "Remaining balance",
    from: "from",
    billing: BillingLabels {
        monthly: "Monthly",
        yearly: "Yearly",
        every_months: "Every {n} months",
        every_years: "Every {n} years",
        total_monthly: "Per month",
        total_yearly: "Per year",
    },
};

const ITALIAN: QuoteLabels = QuoteLabels {
    code: "it",
    quote: "PREVENTIVO",
    recipient: "Destinatario",
    created: "Creato il",
    updated: "Aggiornato il",
    scope: "Attività previste",
    estimate_amount: "Stima · Importo",
    amount: "Importo",
    total: "Totale preventivo",
    deposit: "Acconto",
    balance: "Saldo",
    from: "da",
    billing: BillingLabels {
        monthly: "Ogni mese",
        yearly: "Ogni anno",
        every_months: "Ogni {n} mesi",
        every_years: "Ogni {n} anni",
        total_monthly: "Al mese",
        total_yearly: "All’anno",
    },
};
