//! User-facing undo/redo step titles. History's English identifiers and
//! arbitrary text payloads remain exactly as stored. Translation is a
//! read-only projection of the current app catalog, never a history edit.
use std::collections::HashMap;

type Messages = HashMap<&'static str, &'static str>;

const PROFILE_PREFIX: &str = "Set color profile \""; // i18n: literal — stable stored prefix, not complete UI text
// A full verb-bearing translation can be supplied by each locale later.
// Keep this marked even while its 27 translations are missing.
const PROFILE_TEMPLATE: &str = crate::message!("Set color profile \"{0}\"");

pub(crate) fn profile_step_name(name: &str) -> String {
    format!("{PROFILE_PREFIX}{name}\"")
}

fn catalog<'a>(messages: &Messages, key: &'a str) -> &'a str {
    messages.get(key).copied().unwrap_or(key)
}

fn format(template: &str, args: &[(&str, &str)]) -> String {
    crate::i18n::format_message(template, |index, out| {
        if let Some((_, text)) = args.iter().find(|(key, _)| *key == index) {
            out.push_str(text);
            true
        } else {
            false
        }
    })
}

fn shown_name(source: &str, messages: &Messages) -> String {
    // The only dynamic legacy step recognized is exactly this producer's
    // stable prefix and one outer closing quote. A name may itself contain
    // quotes, braces or words that happen to be catalog keys. It remains
    // one literal argument, not another translation or template.
    if let Some(profile) = source.strip_prefix(PROFILE_PREFIX).and_then(|rest| rest.strip_suffix('"')) {
        if let Some(&template) = messages.get(PROFILE_TEMPLATE) {
            return format(template, &[("0", profile)]);
        }
        // Meaningful current translation without synthesizing a missing
        // verb/grammar: the existing color-profile label plus exact quoted
        // name in the existing two-argument catalog format. English keeps
        // the stable full step as before.
        if let Some(&label) = messages.get(crate::message!("Color profile")) {
            let quoted = format!("\"{profile}\"");
            let template = catalog(messages, crate::message!("{0}: {1}"));
            return format(template, &[("0", label), ("1", &quoted)]);
        }
        return source.to_owned();
    }
    if let Some(&translated) = messages.get(source) {
        return translated.to_owned();
    }
    // Existing translated labels describe these exact operations (Crop &
    // Resize is the actual crop canvas tool); missing history-specific
    // translations remain independently marked at their raw producers.
    let existing = match source {
        "duplicate layer" => Some(crate::message!("Duplicate layer")), // i18n: literal — persisted step ID
        "feather" => Some(crate::message!("Feather")),                 // i18n: literal — persisted step ID
        "hide background" => Some(crate::message!("Background hidden")), // i18n: literal — persisted step ID
        "Crop canvas" => Some(crate::message!("Crop & Resize")),       // i18n: literal — persisted step ID
        _ => None,
    };
    existing.and_then(|key| messages.get(key).copied()).unwrap_or(source).to_owned()
}

fn shown_notice(undo: bool, name: Option<&str>, messages: &Messages) -> String {
    if let Some(name) = name {
        let shown = shown_name(name, messages);
        let key = if undo { crate::message!("Undo {0}") } else { crate::message!("Redo {0}") };
        format(catalog(messages, key), &[("0", &shown)])
    } else {
        catalog(messages, if undo { crate::message!("Undo") } else { crate::message!("Redo") }).to_owned()
    }
}

/// Presentation name only. Native hosts that style the verb separately use
/// the same name mapping as the complete core notice. The input is never
/// returned into canvas history, the action trail, or a user profile.
#[uniffi::export]
pub fn localized_history_step_name(source: String) -> String {
    crate::i18n::with_messages(|messages| shown_name(&source, messages))
}

pub(crate) fn notice(undo: bool, name: Option<&str>) -> String {
    // One catalog snapshot for both verb and title, even if the language
    // changes while a UI thread is presenting the result.
    crate::i18n::with_messages(|messages| shown_notice(undo, name, messages))
}

#[cfg(test)]
mod tests {
    use super::*;
    use menrva_engine::canvas_history::Step;

    fn language(tag: &str) -> Messages {
        crate::i18n::messages_for(&[crate::i18n::language_tag(tag)])
    }

    #[test]
    fn history_serialization_and_locale_projection_preserve_profile_text() {
        // A real persisted history step's raw String, including quotes,
        // interpolation-looking text and an exact existing UI key inside
        // the user-provided profile description.
        let profile = "Duplicate layer \"{0}\" Ω 日本";
        let raw = profile_step_name(profile);
        assert_eq!(raw, "Set color profile \"Duplicate layer \"{0}\" Ω 日本\"");
        let step = Step::<()> {
            made: 7,
            name: Some(raw.clone()),
            doc: None,
            pixels: vec![],
            selection: None,
            flip: None,
            stores: vec![],
        };
        let saved = serde_json::to_vec(&step).unwrap();
        let loaded: Step<()> = serde_json::from_slice(&saved).unwrap();
        let key = loaded.name.as_deref().unwrap();
        let en = language("en");
        let zh = language("zh-Hans");
        let de = language("de-DE");
        let ja = language("ja");
        assert_eq!(shown_name(key, &en), raw);
        assert_eq!(shown_notice(true, Some(key), &en), format!("Undo {raw}"));
        assert_eq!(shown_name(key, &zh), format!("色彩配置文件：\"{profile}\""));
        assert_eq!(shown_notice(true, Some(key), &zh), format!("撤销色彩配置文件：\"{profile}\""));
        assert_eq!(shown_notice(false, Some(key), &de), format!("Wiederholen: Farbprofil: \"{profile}\""));
        assert_eq!(shown_notice(true, Some(key), &ja), format!("カラープロファイル: \"{profile}\"を取り消す"));
        assert_eq!(shown_name(key, &en), raw, "English after switching languages retains exact raw text");
        assert_eq!(loaded.name, Some(raw));
        assert_eq!(serde_json::to_vec(&loaded).unwrap(), saved, "presentation never migrates history bytes");

        // Exact catalog alias fallback, never a case-insensitive or prefix
        // match that would rewrite somebody else's user/plugin label.
        assert_eq!(shown_name("duplicate layer", &en), "duplicate layer");
        assert_eq!(shown_name("duplicate layer", &zh), "复制图层");
        assert_eq!(shown_name("feather", &zh), "羽化");
        assert_eq!(shown_name("hide background", &zh), "隐藏背景");
        assert_eq!(shown_name("Crop canvas", &zh), "裁剪与调整大小");
        assert_eq!(
            shown_name("split held frame", &zh),
            "split held frame",
            "actual catalog gap, no invented translation"
        );
        assert_eq!(shown_name("duplicate layer user label", &zh), "duplicate layer user label");
        assert_eq!(shown_name("Set color profile \"incomplete", &zh), "Set color profile \"incomplete");
        assert_eq!(shown_notice(false, None, &zh), "重做");
        // Future locale may supply the exact whole action template. This
        // isolated lookup test proves it takes precedence and its argument
        // is never parsed again; not a shipped catalog translation.
        let mut test = zh;
        test.insert(PROFILE_TEMPLATE, "[{0}]");
        assert_eq!(shown_name(key, &test), format!("[{profile}]"));
        eprintln!("NATIVE HISTORY SERIALIZED STEP LOCALE PROJECTION EXECUTED");
    }

    #[test]
    fn native_profile_undo_redo_remain_stable_across_actual_catalogs() {
        let s = crate::tests::session(32, 32).expect("native GPU session required for history witness");
        assert!(s.change_profile("Display P3".to_owned()));
        let raw = s.undo().expect("actual profile undo step");
        assert_eq!(raw, "Set color profile \"Display P3\"");
        assert_eq!(s.profile(), "sRGB IEC61966-2.1");
        assert_eq!(shown_notice(true, Some(&raw), &language("zh-Hans")), "撤销色彩配置文件：\"Display P3\"");
        assert_eq!(shown_notice(true, Some(&raw), &language("de")), "Rückgängig: Farbprofil: \"Display P3\"");
        let redone = s.redo().expect("actual profile redo step");
        assert_eq!(redone, raw);
        assert_eq!(s.profile(), "Display P3");
        assert_eq!(shown_notice(false, Some(&redone), &language("en")), "Redo Set color profile \"Display P3\"");
        eprintln!("NATIVE ACTUAL PROFILE UNDO REDO STABLE IDENTIFIER EXECUTED");
    }
}
