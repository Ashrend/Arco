//! Preserve diagnostic context until the UI knows which language to display.
use arco_presentation::ui::{
    FontLocale,
    i18n::{self, Text},
};
use std::{error::Error, fmt, io};

#[derive(Clone, Debug)]
pub(crate) enum Issue {
    Context(Text, String),
    Detail(String),
}
impl Issue {
    pub fn from_error(error: &(dyn Error + 'static)) -> Self {
        let cause = error
            .downcast_ref::<io::Error>()
            .and_then(io::Error::get_ref)
            .and_then(|e| e.downcast_ref::<Self>());
        cause
            .or_else(|| error.downcast_ref::<Self>())
            .cloned()
            .unwrap_or_else(|| Self::Detail(error.to_string()))
    }
    pub fn localized(&self, locale: FontLocale) -> String {
        match self {
            Self::Context(key, detail) => format!("{}: {detail}", key.get(locale)),
            Self::Detail(detail) => i18n::builtin(detail, locale).to_owned(),
        }
    }
}
impl fmt::Display for Issue {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.localized(FontLocale::ZhCn))
    }
}
impl Error for Issue {}
