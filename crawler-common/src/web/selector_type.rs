use net_utils::net::webdriver::SelectorType as NetSelectorType;
use thirtyfour::By;

/// Selector type for DOM element selection.
/// Maps 1:1 to proto enum values and net-utils SelectorType.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectorType {
    Id = 1,
    ClassName = 2,
    Css = 3,
    Xpath = 4,
    Name = 5,
    Tag = 6,
    LinkText = 7,
}

impl SelectorType {
    /// Convert from proto i32 value. Returns None for 0 (NONE/EMPTY).
    pub fn from_i32(value: i32) -> Option<Self> {
        match value {
            1 => Some(Self::Id),
            2 => Some(Self::ClassName),
            3 => Some(Self::Css),
            4 => Some(Self::Xpath),
            5 => Some(Self::Name),
            6 => Some(Self::Tag),
            7 => Some(Self::LinkText),
            _ => None,
        }
    }

    /// Convert to thirtyfour::By for WebDriver element selection.
    pub fn to_by(self, selector: &str) -> By {
        match self {
            Self::Id => By::Id(selector),
            Self::ClassName => By::ClassName(selector),
            Self::Css => By::Css(selector),
            Self::Xpath => By::XPath(selector),
            Self::Name => By::Name(selector),
            Self::Tag => By::Tag(selector),
            Self::LinkText => By::LinkText(selector),
        }
    }

    /// Convert to CSS selector string for scraper crate (HTTP mode).
    /// Only Id, ClassName, Css, Tag have direct CSS equivalents.
    /// Xpath uses simplified conversion; Name and LinkText fall back to tag search.
    pub fn to_css_selector(self, selector: &str) -> String {
        match self {
            Self::Id => format!("#{selector}"),
            Self::ClassName => format!(".{selector}"),
            Self::Css => selector.to_string(),
            Self::Tag => selector.to_string(),
            Self::Xpath => xpath_to_css_simple(selector),
            Self::Name => format!("[name=\"{selector}\"]"),
            Self::LinkText => format!("a:contains(\"{selector}\")"),
        }
    }
}

impl From<SelectorType> for NetSelectorType {
    fn from(st: SelectorType) -> Self {
        NetSelectorType::new(st as i32).unwrap_or(NetSelectorType::ByCSS)
    }
}

impl From<NetSelectorType> for SelectorType {
    fn from(nst: NetSelectorType) -> Self {
        match nst {
            NetSelectorType::ById => SelectorType::Id,
            NetSelectorType::ByClassName => SelectorType::ClassName,
            NetSelectorType::ByCSS => SelectorType::Css,
            NetSelectorType::ByXPath => SelectorType::Xpath,
            NetSelectorType::ByName => SelectorType::Name,
            NetSelectorType::ByTag => SelectorType::Tag,
            NetSelectorType::ByLinkText => SelectorType::LinkText,
        }
    }
}

/// Simplified XPath to CSS selector conversion.
/// Only handles basic patterns like `//div[@class='foo']`.
fn xpath_to_css_simple(xpath: &str) -> String {
    xpath
        .replace("//", "")
        .replace('/', " > ")
        .replace("[@class='", ".")
        .replace("']", "")
        .replace('[', ":")
        .replace(']', "")
        .replace("@id=", "#")
        .replace('\'', "")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_from_i32() {
        assert_eq!(SelectorType::from_i32(0), None);
        assert_eq!(SelectorType::from_i32(1), Some(SelectorType::Id));
        assert_eq!(SelectorType::from_i32(3), Some(SelectorType::Css));
        assert_eq!(SelectorType::from_i32(4), Some(SelectorType::Xpath));
        assert_eq!(SelectorType::from_i32(99), None);
    }

    #[test]
    fn test_to_css_selector() {
        assert_eq!(SelectorType::Id.to_css_selector("main"), "#main");
        assert_eq!(SelectorType::ClassName.to_css_selector("card"), ".card");
        assert_eq!(SelectorType::Css.to_css_selector("div.a > p"), "div.a > p");
        assert_eq!(SelectorType::Tag.to_css_selector("article"), "article");
    }
}
