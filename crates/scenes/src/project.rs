//! Projects of Wallpaper Engine: what `project.json` says, and what the user can change about them.

use crate::Parts;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

pub const PROJECT_FILE: &str = "project.json";
/// Large scenes embed whole localisation tables in `project.json`.
const LIMIT: u64 = 4 * 1024 * 1024;

/// A wallpaper is an engine wallpaper when its asset path is a `project.json`.
pub fn is_project_path(path: &str) -> bool {
    path.rsplit(['\\', '/'])
        .next()
        .is_some_and(|name| name.eq_ignore_ascii_case(PROJECT_FILE))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProjectType {
    Scene,
    Web,
    Video,
    Unsupported,
}

impl ProjectType {
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "scene" => Self::Scene,
            "web" => Self::Web,
            "video" => Self::Video,
            _ => Self::Unsupported,
        }
    }

}

#[derive(Debug, Clone, PartialEq)]
pub enum PropertyKind {
    Bool,
    Slider { min: f64, max: f64, step: f64 },
    Combo(Vec<(String, Value)>),
    Color,
    Text,
    /// A heading or note with nothing to edit.
    Label,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Property {
    pub key: String,
    pub label: String,
    pub kind: PropertyKind,
    pub default: Value,
    pub order: f64,
    pub condition: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Project {
    pub title: String,
    pub kind: ProjectType,
    pub file: String,
    pub preview: String,
    pub tags: Vec<String>,
    pub rating: String,
    pub workshop_id: String,
    pub properties: Vec<Property>,
}

impl Project {
    pub fn parse(value: &Value) -> Option<Self> {
        if !value.is_object() {
            return None;
        }
        let text = |key: &str| value.text(key).trim().to_string();
        let kind = ProjectType::parse(&text("type"));
        let general = value.get("general");
        let strings = general
            .and_then(|general| general.get("localization"))
            .and_then(|tables| tables.get("en-us").or_else(|| tables.get("en")));
        let mut properties: Vec<Property> = general
            .and_then(|general| general.get("properties")?.as_object())
            .map(|entries| {
                entries
                    .iter()
                    .filter_map(|(key, entry)| parse_property(key, entry, strings))
                    .collect()
            })
            .unwrap_or_default();
        properties.sort_by(|a, b| a.order.total_cmp(&b.order).then_with(|| a.key.cmp(&b.key)));
        let workshop_id = match value.get("workshopid") {
            Some(Value::String(id)) => id.trim().to_string(),
            Some(Value::Number(id)) => id.to_string(),
            _ => String::new(),
        };
        Some(Self {
            title: plain_text(&text("title")),
            kind,
            file: text("file"),
            preview: text("preview"),
            tags: value.list("tags").iter().filter_map(Value::as_str).map(str::to_string).collect(),
            rating: text("contentrating"),
            workshop_id,
            properties,
        })
    }

    /// Every property with a value: what the user has changed, and what the maker wanted.
    pub fn values(&self, saved: &BTreeMap<String, Value>) -> BTreeMap<String, Value> {
        self.properties
            .iter()
            .filter(|property| property.kind != PropertyKind::Label)
            .map(|property| {
                let value = saved
                    .get(&property.key)
                    .filter(|value| property.accepts(value))
                    .unwrap_or(&property.default);
                (property.key.clone(), value.clone())
            })
            .collect()
    }

    /// Properties whose condition holds for the given values.
    pub fn visible(&self, values: &BTreeMap<String, Value>) -> Vec<&Property> {
        self.properties
            .iter()
            .filter(|property| condition_holds(&property.condition, values))
            .collect()
    }
}

impl Property {
    pub fn accepts(&self, value: &Value) -> bool {
        match &self.kind {
            PropertyKind::Bool => value.as_bool().is_some(),
            PropertyKind::Slider { .. } => value.as_f64().is_some_and(f64::is_finite),
            PropertyKind::Combo(options) => options.iter().any(|(_, option)| option == value),
            PropertyKind::Color => value.as_str().is_some_and(|text| parse_color(text).is_some()),
            PropertyKind::Text => value.as_str().is_some_and(|text| text.len() <= 2048),
            PropertyKind::Label => false,
        }
    }
}

/// Whole numbers stay whole, so that `3` is not another value than `3.0`.
pub fn from_number(number: f64) -> Value {
    if number.fract() == 0.0 && number.abs() < 1e15 { Value::from(number as i64) } else { Value::from(number) }
}

fn number(value: Option<&Value>) -> Option<f64> {
    match value? {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => text.trim().parse().ok(),
        _ => None,
    }
    .filter(|number: &f64| number.is_finite())
}

fn parse_property(key: &str, entry: &Value, strings: Option<&Value>) -> Option<Property> {
    let localized = |raw: &str| -> String {
        let text = strings
            .and_then(|table| table.get(raw)?.as_str())
            .unwrap_or(raw);
        plain_text(text)
    };
    let value = entry.get("value");
    let raw_kind = entry.get("type")?.as_str()?.to_ascii_lowercase();
    let (kind, default) = match raw_kind.as_str() {
        "bool" => (
            PropertyKind::Bool,
            Value::Bool(match value {
                Some(Value::Bool(on)) => *on,
                Some(Value::Number(number)) => number.as_f64() != Some(0.0),
                Some(Value::String(text)) => text.eq_ignore_ascii_case("true") || text == "1",
                _ => false,
            }),
        ),
        "slider" => {
            let min = number(entry.get("min")).unwrap_or(0.0);
            let max = number(entry.get("max")).unwrap_or(100.0);
            let (min, max) = if max > min { (min, max) } else { (min, min + 1.0) };
            let fraction = entry.flag("fraction") == Some(true)
                || number(entry.get("precision")).unwrap_or(0.0) > 0.0;
            let step = number(entry.get("step")).filter(|step| *step > 0.0).unwrap_or(
                if fraction || max - min <= 2.0 {
                    (max - min) / 100.0
                } else {
                    1.0
                },
            );
            let value = number(value).unwrap_or(min).clamp(min, max);
            (PropertyKind::Slider { min, max, step }, from_number(value))
        }
        "combo" => {
            let options: Vec<(String, Value)> = entry
                .list("options")
                .iter()
                .filter_map(|option| {
                    let value = option.get("value")?.clone();
                    let label = Some(localized(option.text("label"))).filter(|label| !label.is_empty());
                    let label = label.unwrap_or_else(|| display(&value));
                    Some((label, value))
                })
                .take(64)
                .collect();
            if options.is_empty() {
                return None;
            }
            // Authors mix "1" and 1 between the default and the option list.
            let chosen = options
                .iter()
                .find(|(_, option)| value.is_some_and(|value| display(option) == display(value)))
                .unwrap_or(&options[0])
                .1
                .clone();
            (PropertyKind::Combo(options), chosen)
        }
        "color" => {
            let text = value.and_then(Value::as_str).unwrap_or("0 0 0");
            let text = if parse_color(text).is_some() { text } else { "0 0 0" };
            (PropertyKind::Color, Value::String(text.to_string()))
        }
        "textinput" => (
            PropertyKind::Text,
            Value::String(value.and_then(Value::as_str).unwrap_or("").to_string()),
        ),
        "text" | "html" | "group" => (PropertyKind::Label, Value::Null),
        // Files, folders and textures need an import step the engine does not offer.
        _ => return None,
    };
    let raw_label = entry.text("text");
    let mut label = localized(raw_label);
    if label.is_empty() {
        if kind == PropertyKind::Label {
            return None;
        }
        label = key.to_string();
    }
    Some(Property {
        key: key.to_string(),
        label: friendly_label(&label),
        kind,
        default,
        order: number(entry.get("order")).unwrap_or(0.0),
        condition: entry.text("condition").trim().to_string(),
    })
}

/// Wallpaper Engine ships these labels as translation keys.
fn friendly_label(label: &str) -> String {
    match label {
        "ui_browse_properties_scheme_color" => return "Scheme color".into(),
        "ui_browse_properties_playback_rate" => return "Playback rate".into(),
        _ => {}
    }
    let Some(rest) = label
        .strip_prefix("ui_browse_properties_")
        .or_else(|| label.strip_prefix("ui_editor_properties_"))
        .or_else(|| label.strip_prefix("ui_"))
    else {
        return label.to_string();
    };
    let text = rest.replace('_', " ");
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => label.to_string(),
    }
}

/// Drops markup, entities and line breaks from author-written text.
pub fn plain_text(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len().min(256));
    let mut rest = raw;
    while let Some(start) = rest.find('<') {
        out.push_str(&rest[..start]);
        let tail = &rest[start..];
        let is_tag = tail[1..]
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '/' || c == '!');
        match tail.find('>').filter(|_| is_tag) {
            Some(end) => {
                out.push(' ');
                rest = &tail[end + 1..];
            }
            None => {
                out.push('<');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    let decoded = out
        .replace("&nbsp;", " ")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&");
    let mut text = decoded
        .split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if text.chars().count() > 160 {
        text = text.chars().take(159).collect::<String>() + "…";
    }
    text
}

/// Three 0..1 components as Wallpaper Engine stores them ("0.2 0.4 1").
pub fn parse_color(text: &str) -> Option<[f32; 3]> {
    let mut parts = text.split_whitespace();
    let mut color = [0f32; 3];
    for slot in &mut color {
        *slot = parts.next()?.parse::<f32>().ok().filter(|v| v.is_finite())?;
    }
    if parts.next().is_some() {
        return None;
    }
    // Some projects store 0..255 components.
    if color.iter().any(|v| *v > 1.0) {
        for slot in &mut color {
            *slot /= 255.0;
        }
    }
    Some(color.map(|v| v.clamp(0.0, 1.0)))
}

pub fn format_color(color: [f32; 3]) -> String {
    let part = |v: f32| {
        let text = format!("{:.5}", v.clamp(0.0, 1.0));
        let text = text.trim_end_matches('0').trim_end_matches('.');
        text.to_string()
    };
    format!("{} {} {}", part(color[0]), part(color[1]), part(color[2]))
}

pub fn display(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Number(number) => from_number(number.as_f64().unwrap_or(0.0)).to_string(),
        other => other.to_string(),
    }
}

/// Resolves a file named by `project.json`, refusing anything outside the project folder.
pub fn contained_file(folder: &Path, raw: &str) -> Option<PathBuf> {
    let raw = raw.trim();
    if raw.is_empty() || raw.contains('\0') || raw.contains(':') {
        return None;
    }
    let mut relative = PathBuf::new();
    for component in Path::new(&raw.replace('/', "\\").replace('\\', "/")).components() {
        match component {
            Component::Normal(part) => relative.push(part),
            Component::CurDir => {}
            _ => return None,
        }
    }
    (!relative.as_os_str().is_empty()).then(|| folder.join(relative))
}

/// Evaluates the small expression language of property conditions
/// (`mode.value == "a" && !glow.value`). Anything it cannot read counts as visible,
/// so an unusual condition never hides a control.
pub fn condition_holds(condition: &str, values: &BTreeMap<String, Value>) -> bool {
    if condition.trim().is_empty() {
        return true;
    }
    let Some(tokens) = tokenize(condition) else {
        return true;
    };
    let mut parser = Condition {
        tokens: &tokens,
        position: 0,
        values,
        depth: 0,
    };
    match parser.either() {
        Some(value) if parser.position == tokens.len() => truthy(&value),
        _ => true,
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Word(String),
    Text(String),
    Number(f64),
    Symbol(&'static str),
}

fn tokenize(source: &str) -> Option<Vec<Token>> {
    let chars: Vec<char> = source.chars().collect();
    let mut tokens = Vec::new();
    let mut index = 0;
    while index < chars.len() {
        let c = chars[index];
        if c.is_whitespace() {
            index += 1;
            continue;
        }
        if c == '"' || c == '\'' {
            let end = (index + 1..chars.len()).find(|at| chars[*at] == c)?;
            tokens.push(Token::Text(chars[index + 1..end].iter().collect()));
            index = end + 1;
            continue;
        }
        if c.is_ascii_digit() || (c == '.' && chars.get(index + 1).is_some_and(char::is_ascii_digit)) {
            let end = (index..chars.len())
                .find(|at| !(chars[*at].is_ascii_digit() || chars[*at] == '.'))
                .unwrap_or(chars.len());
            tokens.push(Token::Number(
                chars[index..end].iter().collect::<String>().parse().ok()?,
            ));
            index = end;
            continue;
        }
        if c.is_alphabetic() || c == '_' || c == '$' {
            let end = (index..chars.len())
                .find(|at| !(chars[*at].is_alphanumeric() || matches!(chars[*at], '_' | '.' | '$')))
                .unwrap_or(chars.len());
            tokens.push(Token::Word(chars[index..end].iter().collect()));
            index = end;
            continue;
        }
        let rest: String = chars[index..chars.len().min(index + 3)].iter().collect();
        let symbol = [
            "===", "!==", "==", "!=", "<=", ">=", "&&", "||", "<", ">", "!", "(", ")", "-",
        ]
        .into_iter()
        .find(|symbol| rest.starts_with(symbol))?;
        tokens.push(Token::Symbol(symbol));
        index += symbol.len();
    }
    Some(tokens)
}

fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(on) => *on,
        Value::Number(number) => number.as_f64() != Some(0.0),
        Value::String(text) => !text.is_empty(),
        _ => true,
    }
}

struct Condition<'a> {
    tokens: &'a [Token],
    position: usize,
    values: &'a BTreeMap<String, Value>,
    depth: u32,
}

impl Condition<'_> {
    fn take(&mut self, symbol: &str) -> bool {
        let found = matches!(self.tokens.get(self.position), Some(Token::Symbol(s)) if *s == symbol);
        self.position += usize::from(found);
        found
    }

    fn either(&mut self) -> Option<Value> {
        self.depth += 1;
        if self.depth > 32 {
            return None;
        }
        let mut left = self.both()?;
        while self.take("||") {
            let right = self.both()?;
            left = Value::Bool(truthy(&left) || truthy(&right));
        }
        self.depth -= 1;
        Some(left)
    }

    fn both(&mut self) -> Option<Value> {
        let mut left = self.compare()?;
        while self.take("&&") {
            let right = self.compare()?;
            left = Value::Bool(truthy(&left) && truthy(&right));
        }
        Some(left)
    }

    fn compare(&mut self) -> Option<Value> {
        let left = self.unary()?;
        for symbol in ["===", "!==", "==", "!=", "<=", ">=", "<", ">"] {
            if self.take(symbol) {
                let right = self.unary()?;
                let equal = loosely_equal(&left, &right);
                return Some(Value::Bool(match symbol {
                    "===" | "==" => equal,
                    "!==" | "!=" => !equal,
                    _ => {
                        let (a, b) = (number(Some(&left))?, number(Some(&right))?);
                        match symbol {
                            "<=" => a <= b,
                            ">=" => a >= b,
                            "<" => a < b,
                            _ => a > b,
                        }
                    }
                }));
            }
        }
        Some(left)
    }

    fn unary(&mut self) -> Option<Value> {
        if self.take("!") {
            let value = self.unary()?;
            return Some(Value::Bool(!truthy(&value)));
        }
        if self.take("-") {
            return Some(from_number(-number(Some(&self.unary()?))?));
        }
        if self.take("(") {
            let value = self.either()?;
            return self.take(")").then_some(value);
        }
        let token = self.tokens.get(self.position)?.clone();
        self.position += 1;
        match token {
            Token::Text(text) => Some(Value::String(text)),
            Token::Number(value) => Some(from_number(value)),
            Token::Word(word) => match word.as_str() {
                "true" => Some(Value::Bool(true)),
                "false" => Some(Value::Bool(false)),
                "null" | "undefined" => Some(Value::Null),
                _ => {
                    let key = word.strip_suffix(".value").unwrap_or(&word);
                    self.values.get(key).cloned()
                }
            },
            Token::Symbol(_) => None,
        }
    }
}

fn loosely_equal(left: &Value, right: &Value) -> bool {
    if left == right {
        return true;
    }
    match (left, right) {
        (Value::Bool(on), other) | (other, Value::Bool(on)) => match other {
            Value::String(text) if text.eq_ignore_ascii_case("true") => *on,
            Value::String(text) if text.eq_ignore_ascii_case("false") => !*on,
            other => number(Some(other)).is_some_and(|n| n == f64::from(u8::from(*on))),
        },
        (a, b) => match (number(Some(a)), number(Some(b))) {
            (Some(a), Some(b)) => a == b,
            _ => false,
        },
    }
}

/// Reads a `project.json`.
pub fn read(file: &Path) -> Result<Project, String> {
    let size = std::fs::metadata(file).map_err(|error| error.to_string())?.len();
    if size > LIMIT {
        return Err("Its project.json is too large.".into());
    }
    let bytes = std::fs::read(file).map_err(|error| error.to_string())?;
    let text = String::from_utf8_lossy(&bytes);
    let value = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|_| "Its project.json is damaged.")?;
    Project::parse(&value).ok_or_else(|| "Its project.json does not describe a wallpaper.".into())
}

/// The project a file or folder stands for, if there is one.
pub fn project_in(path: &Path) -> Option<PathBuf> {
    let file = if path.is_dir() { path.join(PROJECT_FILE) } else { path.to_owned() };
    (is_project_path(&file.to_string_lossy()) && file.is_file()).then_some(file)
}

/// The number a project has in the Workshop. Downloads are in a folder with that name.
pub fn workshop_id(project: &Project, file: &Path) -> Option<u64> {
    let folder = file.parent().and_then(Path::file_name).map(|name| name.to_string_lossy().into_owned());
    let known = project.workshop_id.parse().ok();
    known.or_else(|| folder.filter(|name| name.len() >= 6)?.parse().ok()).filter(|id| *id > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROJECT: &str = r#"{
        "title":"Neon <b>City</b>","type":"Scene","file":"scene.json","preview":"preview.gif",
        "tags":["Cyberpunk"],"contentrating":"Everyone","workshopid":"123",
        "general":{
            "localization":{"en-us":{"ui_rain":"Rain amount"}},
            "properties":{
                "schemecolor":{"order":0,"text":"ui_browse_properties_scheme_color","type":"color","value":"0.1 0.2 0.3"},
                "rain":{"order":3,"text":"ui_rain","type":"slider","min":0,"max":10,"value":4},
                "glow":{"order":1,"text":"Glow","type":"bool","value":true},
                "tint":{"order":2,"text":"Tint","type":"combo","value":"2","condition":"glow.value == true",
                    "options":[{"label":"Red","value":"1"},{"label":"Blue","value":"2"}]},
                "note":{"order":4,"text":"<h3>About</h3>","type":"text"},
                "image":{"order":5,"text":"Image","type":"file","value":""}
            }}}"#;

    fn project() -> Project {
        Project::parse(&serde_json::from_str(PROJECT).unwrap()).unwrap()
    }

    #[test]
    fn a_project_file_is_recognised_by_name_only() {
        assert!(is_project_path(r"C:\w\123\project.json"));
        assert!(is_project_path("C:/w/123/Project.JSON"));
        assert!(!is_project_path(r"C:\w\project.json.mp4"));
        assert!(!is_project_path(r"C:\project.json\clip.mp4"));
    }

    #[test]
    fn reads_metadata_and_editable_properties_in_order() {
        let project = project();
        assert_eq!(project.title, "Neon City");
        assert_eq!(project.kind, ProjectType::Scene);
        assert_eq!(project.workshop_id, "123");
        let labels: Vec<&str> = project.properties.iter().map(|p| p.label.as_str()).collect();
        assert_eq!(labels, ["Scheme color", "Glow", "Tint", "Rain amount", "About"]);
    }

    #[test]
    fn saved_values_override_defaults_only_when_they_fit_the_property() {
        let saved = serde_json::from_str(r#"{"rain":7,"glow":"yes","tint":"9","gone":1}"#).unwrap();
        let values = project().values(&saved);
        assert_eq!(values["rain"], Value::from(7));
        assert_eq!(values["glow"], Value::Bool(true));
        assert_eq!(values["tint"], Value::String("2".into()));
        assert!(!values.contains_key("gone") && !values.contains_key("note"));
    }

    #[test]
    fn conditions_hide_and_show_properties() {
        let project = project();
        let shown = |json: &str| {
            let values = project.values(&serde_json::from_str(json).unwrap());
            project.visible(&values).iter().any(|p| p.key == "tint")
        };
        assert!(shown("{}"));
        assert!(!shown(r#"{"glow":false}"#));
    }

    #[test]
    fn condition_language_covers_common_expressions() {
        let values = BTreeMap::from([
            ("a".to_string(), Value::Bool(true)),
            ("n".to_string(), Value::from(3)),
            ("s".to_string(), Value::String("2".into())),
        ]);
        for (source, expected) in [
            ("a.value", true),
            ("!a.value", false),
            ("a.value == true && n.value > 2", true),
            ("a.value === false || s.value == 2", true),
            ("(n.value <= 2) || !(s.value != '2')", true),
            ("n.value >= 4", false),
            ("n.value > -1", true),
            // Unknown names and syntax stay visible.
            ("missing.value == 1", true),
            ("a.value ? 1 : 0", true),
            ("((((", true),
        ] {
            assert_eq!(condition_holds(source, &values), expected, "{source}");
        }
        let deep = "(".repeat(5000);
        assert!(condition_holds(&deep, &values));
    }

    #[test]
    fn project_files_cannot_escape_their_folder() {
        let folder = Path::new("C:/w/1");
        assert!(contained_file(folder, "video/clip.mp4").is_some());
        assert!(contained_file(folder, r"sub\index.html").is_some());
        for bad in ["", "../x.mp4", r"..\x.mp4", r"C:\Windows\win.ini", "/etc/passwd", "a/../../b"] {
            assert!(contained_file(folder, bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn colors_round_trip_and_accept_byte_components() {
        assert_eq!(parse_color("1 0.5 0"), Some([1.0, 0.5, 0.0]));
        assert_eq!(parse_color("255 0 0"), Some([1.0, 0.0, 0.0]));
        assert_eq!(parse_color("1 1"), None);
        assert_eq!(format_color([1.0, 0.5, 0.0]), "1 0.5 0");
    }

    #[test]
    fn markup_is_removed_from_labels() {
        assert_eq!(plain_text("<b>Hi</b><br>there &amp; you"), "Hi there & you");
        assert_eq!(plain_text("a < b"), "a < b");
        assert_eq!(plain_text("speed <3"), "speed <3");
    }

}
