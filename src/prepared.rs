//! Reusable, thread-safe bundles. Locale selection belongs to the UI, not the cache.
use std::sync::Arc;

use fluent::{FluentArgs, FluentResource, concurrent::FluentBundle};
use unic_langid::LanguageIdentifier;

use crate::error::Error;

#[derive(Clone)]
pub struct PreparedI18n {
    pub language: LanguageIdentifier,
    bundles: Arc<[FluentBundle<Arc<FluentResource>>]>,
}

impl PreparedI18n {
    /// Sources are ordered from most specific locale to final fallback.
    pub fn from_sources(
        language: LanguageIdentifier,
        sources: impl IntoIterator<Item = (LanguageIdentifier, String)>,
    ) -> Result<Self, Error> {
        let mut bundles = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for (locale, source) in sources {
            if !seen.insert(locale.clone()) {
                continue;
            }
            let resource = FluentResource::try_new(source).map_err(|(_, errors)| {
                Error::FluentErrorsDetected(format!("{locale}: {errors:?}"))
            })?;
            let mut bundle = FluentBundle::new_concurrent(vec![locale]);
            bundle
                .add_resource(Arc::new(resource))
                .map_err(|errors| Error::FluentErrorsDetected(format!("{errors:?}")))?;
            bundles.push(bundle);
        }
        if bundles.is_empty() {
            return Err(Error::InvalidLanguageId(language.to_string()));
        }
        Ok(Self {
            language,
            bundles: bundles.into(),
        })
    }

    pub fn translate(&self, id: &str, args: Option<&FluentArgs>) -> Result<String, Error> {
        let (message_id, attribute) = crate::use_i18n::I18n::decompose_identifier(id)?;
        for bundle in self.bundles.iter() {
            let Some(message) = bundle.get_message(message_id) else {
                continue;
            };
            let pattern = match attribute {
                Some(name) => message.get_attribute(name).map(|a| a.value()),
                None => message.value(),
            };
            let Some(pattern) = pattern else {
                continue;
            };
            let mut errors = Vec::new();
            let result = bundle
                .format_pattern(pattern, args, &mut errors)
                .into_owned();
            return if errors.is_empty() {
                Ok(result)
            } else {
                Err(Error::FluentErrorsDetected(format!("{id}: {errors:?}")))
            };
        }
        Err(Error::MessageIdNotFound(id.to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn owned_sources_fall_back_per_message_and_attribute() {
        let prepared = PreparedI18n::from_sources(
            "zh-CN".parse().unwrap(),
            [
                ("zh-CN".parse().unwrap(), "hello = 你好".to_owned()),
                (
                    "en-US".parse().unwrap(),
                    "hello = Hello\n    .title = Greeting\nmissing = Fallback".to_owned(),
                ),
            ],
        )
        .unwrap();
        assert_eq!(prepared.translate("hello", None).unwrap(), "你好");
        assert_eq!(prepared.translate("hello.title", None).unwrap(), "Greeting");
        assert_eq!(prepared.translate("missing", None).unwrap(), "Fallback");
        assert!(prepared.translate("unknown", None).is_err());
    }
}
