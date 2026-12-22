//! Stored family values that require their own input rules.
use super::{Family, Kind, Parameter};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// A signed amount in ten-thousandths. Files and commands carry decimal strings so JSON readers preserve every digit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Currency(i64);

impl Currency {
    pub fn parse(s: &str) -> Result<Self, String> {
        Self::decimal(s, false)
    }

    fn decimal(s: &str, round: bool) -> Result<Self, String> {
        let invalid = || "currency needs a signed decimal amount within the four-place range".to_string();
        let digits = s.strip_prefix(['-', '+']).unwrap_or(s);
        let (whole, fraction) = digits.split_once('.').unwrap_or((digits, ""));
        // `.5` is half, and leading zeros say nothing.
        let whole = match whole.trim_start_matches('0') {
            "" if !whole.is_empty() || !fraction.is_empty() => "0",
            w => w,
        };
        if whole.is_empty()
            || whole.len() > 16
            || (!round && fraction.len() > 4)
            || !whole.bytes().chain(fraction.bytes()).all(|c| c.is_ascii_digit())
        {
            return Err(invalid());
        }
        let whole = whole.parse::<u64>().map_err(|_| invalid())?;
        let mut fractional = fraction.bytes().take(4).fold(0_i128, |n, digit| n * 10 + i128::from(digit - b'0'));
        fractional *= 10_i128.pow(4 - fraction.len().min(4) as u32);
        let magnitude = i128::from(whole) * 10_000 + fractional + i128::from(fraction.as_bytes().get(4).is_some_and(|d| *d >= b'5'));
        i64::try_from(if s.starts_with('-') { -magnitude } else { magnitude }).map(Currency).map_err(|_| invalid())
    }

    pub(super) fn from_value(v: &Value) -> Result<Self, String> {
        match v {
            Value::Null => Ok(Self(0)),
            Value::String(s) => Self::parse(s),
            Value::Number(n) if n.is_i64() || n.is_u64() => Self::parse(&n.to_string()),
            _ => Err("use a decimal string for a fractional currency amount".into()),
        }
    }

    pub(super) fn rounded(x: f64) -> Result<Self, String> {
        if x.is_finite() && x.abs() < 0.00005 {
            return Ok(Self(0));
        }
        // Round the evaluator's decimal result directly. Multiplication in f64 would turn e.g. -0.00015 into -1.4999999999999998 units.
        Self::decimal(&x.to_string(), true).map_err(|_| "the calculated currency amount is out of range".into())
    }

    pub fn number(self) -> f64 {
        self.0 as f64 / 10_000.0
    }

    /// The amount with `places` after the point, rounded half away from zero; with `rounding`, first rounded to 10, 100
    /// or 1000 for 1, 2 or 3. Exact at every magnitude, so a display format never goes through a float.
    pub fn with_places(self, places: usize, rounding: Option<u8>) -> String {
        let kept = rounding.map_or(places.min(4) as i32, |digits| -i32::from(digits.min(18)));
        let step = 10_i128.pow((4 - kept) as u32);
        let n = i128::from(self.0);
        let units = (n.abs() + step / 2) / step * step;
        let (whole, fraction) = (units / 10_000, units % 10_000);
        let sign = if n < 0 && units != 0 { "-" } else { "" };
        match places {
            0 => format!("{sign}{whole}"),
            1..=4 => format!("{sign}{whole}.{:0width$}", fraction / 10_i128.pow(4 - places as u32), width = places),
            _ => format!("{sign}{whole}.{fraction:04}{}", "0".repeat(places - 4)),
        }
    }
}

impl std::fmt::Display for Currency {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let n = self.0.unsigned_abs();
        write!(f, "{}{}.{:04}", if self.0 < 0 { "-" } else { "" }, n / 10_000, n % 10_000)
    }
}

impl TryFrom<String> for Currency {
    type Error = String;
    fn try_from(v: String) -> Result<Self, String> {
        Self::parse(&v)
    }
}

impl From<Currency> for String {
    fn from(v: Currency) -> String {
        v.to_string()
    }
}

pub fn multiline(s: &str) -> Result<String, String> {
    let max = crate::text::MAX_NOTE;
    if s.len() > max * 4 {
        return Err(format!("multiline text holds up to {max} characters"));
    }
    let lf = s.replace("\r\n", "\n").replace('\r', "\n");
    if lf.chars().count() > max || lf.chars().any(|c| c != '\n' && c != '\t' && c.is_control()) {
        return Err(format!("multiline text holds up to {max} characters, with line breaks and tabs"));
    }
    Ok(lf)
}

pub(super) fn image_value(v: &Value) -> Result<Option<&str>, String> {
    match v {
        Value::Null => Ok(None),
        Value::String(s) if s.strip_prefix("img-").is_some_and(|key| key.len() == 16 && key.bytes().all(|c| c.is_ascii_hexdigit())) => {
            Ok(Some(s))
        }
        _ => Err("an image needs the identifier of an embedded picture or null".into()),
    }
}

impl Parameter {
    pub(crate) fn normalized(&self, v: &Value) -> Result<Option<Value>, String> {
        let result = match self.kind {
            Kind::MultilineText if !v.is_null() => multiline(v.as_str().ok_or("multiline text needs a string")?).map(Value::String),
            Kind::Currency if !v.is_null() => Currency::from_value(v).map(|c| Value::String(c.to_string())),
            _ => return Ok(None),
        };
        result.map(Some).map_err(|e| format!("parameter `{}`: {e}", self.name))
    }
}

impl Family {
    pub(crate) fn normalize_parameters(&mut self) -> Result<(), String> {
        for p in self.parameters.iter_mut().filter(|p| matches!(p.kind, Kind::MultilineText | Kind::Currency)) {
            if let Some(v) = p.normalized(&p.value)? {
                p.value = v;
            }
            for values in self.types.values_mut() {
                if let Some(v) = values.get_mut(&p.name)
                    && let Some(canonical) = p.normalized(v)?
                {
                    *v = canonical;
                }
            }
        }
        for n in &mut self.nested {
            n.family.normalize_parameters()?;
        }
        Ok(())
    }

    fn image_bindings(&self, i: usize) -> Vec<String> {
        let inst = &self.nested_instances[i];
        if inst.params.is_empty() {
            return Vec::new();
        }
        let families = self.instance_families(inst);
        inst.params
            .iter()
            .filter_map(|(name, expr)| {
                let super::Expr::Formula(value) = expr else { return None };
                let literal = !self.parameters.iter().any(|p| p.name == *value);
                (literal && families.iter().any(|n| n.family.parameters.iter().any(|p| p.name == *name && p.kind == Kind::Image)))
                    .then(|| name.clone())
            })
            .collect()
    }

    pub(crate) fn image_ids<'a>(&'a self, out: &mut BTreeSet<&'a str>) {
        for p in self.parameters.iter().filter(|p| p.kind == Kind::Image) {
            for value in std::iter::once(&p.value).chain(self.types.values().filter_map(|set| set.get(&p.name))) {
                if let Some(id) = value.as_str() {
                    out.insert(id);
                }
            }
        }
        for (i, inst) in self.nested_instances.iter().enumerate() {
            for name in self.image_bindings(i) {
                if let Some(super::Expr::Formula(id)) = inst.params.get(&name) {
                    out.insert(id);
                }
            }
        }
        for n in &self.nested {
            n.family.image_ids(out);
        }
    }

    pub fn portable(&self, pictures: &BTreeMap<String, crate::texture::Picture>) -> Self {
        let mut ids = BTreeSet::new();
        self.image_ids(&mut ids);
        let mut family = self.clone();
        family.images.extend(ids.into_iter().filter_map(|id| pictures.get(id).map(|p| (id.to_string(), p.clone()))));
        family
    }
}

impl Family {
    fn collect_pictures(&self, incoming: &mut BTreeMap<String, crate::texture::Picture>) -> Result<(), String> {
        for (id, picture) in &self.images {
            if *id != picture.id() {
                return Err(format!("picture `{id}` does not match its embedded data"));
            }
            incoming.entry(id.clone()).or_insert_with(|| picture.clone());
            if incoming.len() > crate::texture::MAX_IMAGES {
                return Err(format!("a family holds up to {} pictures", crate::texture::MAX_IMAGES));
            }
        }
        for n in &self.nested {
            n.family.collect_pictures(incoming)?;
        }
        Ok(())
    }

    fn clear_pictures(&mut self) {
        self.images.clear();
        for n in &mut self.nested {
            n.family.clear_pictures();
        }
    }

    pub(crate) fn take_pictures(&mut self, incoming: &mut BTreeMap<String, crate::texture::Picture>) -> Result<(), String> {
        self.collect_pictures(incoming)?;
        self.clear_pictures();
        Ok(())
    }

    /// Install a portable definition's payloads into a project or preview. The definition keeps its content keys.
    pub fn intern_pictures(&mut self, library: &mut BTreeMap<String, crate::texture::Picture>) -> Result<(), String> {
        let mut pictures = BTreeMap::new();
        self.collect_pictures(&mut pictures)?;
        self.check_images(|id| library.contains_key(id) || pictures.contains_key(id))?;
        pictures.retain(|id, _| !library.contains_key(id));
        if library.len() + pictures.len() > crate::texture::MAX_IMAGES {
            return Err(format!("the project holds up to {} pictures", crate::texture::MAX_IMAGES));
        }
        library.extend(pictures);
        self.clear_pictures();
        Ok(())
    }

    pub(crate) fn check_images(&self, has: impl Fn(&str) -> bool) -> Result<(), String> {
        let mut ids = BTreeSet::new();
        self.image_ids(&mut ids);
        if let Some(id) = ids.into_iter().find(|id| !has(id)) {
            return Err(format!("image `{id}` is missing from the picture library"));
        }
        Ok(())
    }

    pub(crate) fn normalize_overrides(&self, values: &BTreeMap<String, Value>) -> Vec<(String, Value)> {
        values
            .iter()
            .filter_map(|(name, value)| {
                let p = self.parameters.iter().find(|p| p.name == *name)?;
                let normalized = p.normalized(value).ok()??;
                (normalized != *value).then(|| (name.clone(), normalized))
            })
            .collect()
    }
}

impl Family {
    /// Visit the stable image references in definitions, including literal nested bindings.
    pub(crate) fn image_refs_mut(&mut self, visit: &mut dyn FnMut(&mut String)) {
        for p in self.parameters.iter_mut().filter(|p| p.kind == Kind::Image) {
            if let Value::String(id) = &mut p.value {
                visit(id);
            }
            for set in self.types.values_mut() {
                if let Some(Value::String(id)) = set.get_mut(&p.name) {
                    visit(id);
                }
            }
        }
        for i in 0..self.nested_instances.len() {
            for name in self.image_bindings(i) {
                if let Some(super::Expr::Formula(id)) = self.nested_instances[i].params.get_mut(&name) {
                    visit(id);
                }
            }
        }
        for n in &mut self.nested {
            n.family.image_refs_mut(visit);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Currency;

    #[test]
    fn currency_bounds_and_decimal_rounding_are_exact() {
        for s in ["-922337203685477.5808", "922337203685477.5807", "900719925474.0991"] {
            assert_eq!(Currency::parse(s).unwrap().to_string(), s);
        }
        for (typed, read) in
            [(".5", "0.5000"), ("-.25", "-0.2500"), ("007.1", "7.1000"), ("0000000000000000012", "12.0000"), ("0", "0.0000")]
        {
            assert_eq!(Currency::parse(typed).unwrap().to_string(), read, "{typed}");
        }
        for bad in ["922337203685477.5808", "-922337203685477.5809", "1.00001", "NaN", "1e3", ".", "-", "", "1..2"] {
            assert!(Currency::parse(bad).is_err(), "{bad}");
        }
        for (x, shown) in [(0.00015, "0.0002"), (-0.00015, "-0.0002"), (-0.12344, "-0.1234"), (0.00004999, "0.0000")] {
            assert_eq!(Currency::rounded(x).unwrap().to_string(), shown);
        }
    }

    #[test]
    fn multiline_text_keeps_tabs_and_refuses_other_control_characters() {
        assert_eq!(super::multiline("a\tb\r\nc").unwrap(), "a\tb\nc");
        assert!(super::multiline("a\u{1}b").is_err());
    }

    #[test]
    fn a_price_is_shown_to_the_places_a_format_asks_for_without_a_float() {
        let top = Currency::parse("922337203685477.5807").unwrap();
        assert_eq!(top.with_places(2, None), "922337203685477.58");
        assert_eq!(top.with_places(3, None), "922337203685477.581");
        assert_eq!(top.with_places(0, Some(3)), "922337203685000");
        let low = Currency::parse("-922337203685477.5808").unwrap();
        assert_eq!(low.with_places(2, None), "-922337203685477.58");
        for (amount, places, shown) in [("-0.0049", 2, "0.00"), ("-0.005", 2, "-0.01"), ("12.5", 0, "13"), ("1.25", 6, "1.250000")] {
            assert_eq!(Currency::parse(amount).unwrap().with_places(places, None), shown, "{amount}");
        }
    }
}
