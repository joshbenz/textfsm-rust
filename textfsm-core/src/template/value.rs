//! Value definition parsing and representation.

use fancy_regex::Regex;
use std::collections::HashSet;

use crate::error::TemplateError;
use crate::types::{ValueOption, ValueOptions};

/// A Value definition from the template header.
#[derive(Debug, Clone)]
pub struct ValueDef {
    /// Name of the value (used as column header).
    pub name: String,

    /// Original regex pattern from template.
    pub pattern: String,

    /// Options applied to this value.
    pub options: ValueOptions,

    /// Regex pattern transformed for named capture: `(...)` -> `(?P<name>...)`.
    pub(crate) template_pattern: String,

    /// Compiled regex for List values with nested groups.
    pub(crate) compiled_regex: Option<Regex>,
}

impl ValueDef {
    /// Maximum allowed length for a value name.
    pub const MAX_NAME_LEN: usize = 48;

    /// Parse a Value line: `Value [Options] Name (regex)`
    pub fn parse(line: &str, line_num: usize) -> Result<Self, TemplateError> {
        let trimmed = line.trim();

        if !trimmed.starts_with("Value ") {
            return Err(TemplateError::InvalidValue {
                line: line_num,
                message: "line must start with 'Value '".into(),
            });
        }

        // Remove "Value " prefix
        let rest = &trimmed[6..];

        // Find where the regex starts (first '(')
        let regex_start = rest.find('(').ok_or_else(|| TemplateError::InvalidValue {
            line: line_num,
            message: "regex pattern must be wrapped in parentheses".into(),
        })?;

        let before_regex = rest[..regex_start].trim();
        let pattern = rest[regex_start..].trim();

        // Parse the part before regex for options and name
        let mut parts = before_regex.split_whitespace();
        let first = parts.next();
        let second = parts.next();
        let third = parts.next();

        let (options, name) = match (first, second, third) {
            // missing name
            (None, _, _) => {
                return Err(TemplateError::InvalidValue {
                    line: line_num,
                    message: "missing value name".into(),
                });
            }
            // just name, no options
            (Some(name), None, _) => (HashSet::new(), name.to_string()),
            // names + options
            (Some(opts), Some(name), None) => {
                // Options contain commas or are valid option names
                if opts.contains(',') || ValueOption::parse(opts).is_some() {
                    let options = Self::parse_options(opts, line_num)?;
                    (options, name.to_string())
                } else {
                    // First part is not a valid option, error
                    return Err(TemplateError::InvalidValue {
                        line: line_num,
                        message: format!(
                            "invalid format - expected 'Value [Options] Name (regex)', got unknown token '{}'",
                            opts
                        ),
                    });
                }
            }
            // too many tokens
            (Some(_), Some(_), Some(_)) => {
                return Err(TemplateError::InvalidValue {
                    line: line_num,
                    message: "too many tokens before regex pattern".into(),
                });
            }
        };

        // Validate name length
        if name.len() > Self::MAX_NAME_LEN {
            return Err(TemplateError::InvalidValue {
                line: line_num,
                message: format!(
                    "name '{}' exceeds maximum length of {}",
                    name,
                    Self::MAX_NAME_LEN
                ),
            });
        }

        // Validate name is alphanumeric/underscore
        if !name.chars().all(|c| c.is_alphanumeric() || c == '_') {
            return Err(TemplateError::InvalidValue {
                line: line_num,
                message: format!("name '{}' contains invalid characters", name),
            });
        }

        // Validate regex is wrapped in parentheses
        if !pattern.starts_with('(') || !pattern.ends_with(')') {
            return Err(TemplateError::InvalidValue {
                line: line_num,
                message: "regex must be wrapped in parentheses".into(),
            });
        }

        // Check for escaped closing paren (invalid)
        if pattern.ends_with("\\)") {
            return Err(TemplateError::InvalidValue {
                line: line_num,
                message: "regex cannot end with escaped parenthesis".into(),
            });
        }

        // Normalize pattern: convert Python-style \< and \> to literal < and >
        // In Python's re, \< is not a valid escape so it's treated as literal <
        // In Rust's regex/fancy-regex, \< is a word boundary, so we need to convert
        let pattern = Self::normalize_pattern(pattern);

        // Validate the regex compiles
        Regex::new(&pattern).map_err(|e| TemplateError::InvalidRegex {
            pattern: pattern.to_string(),
            message: e.to_string(),
        })?;

        // Create the named capture group version: (pattern) -> (?P<name>pattern)
        let inner_pattern = &pattern[1..pattern.len() - 1];
        let template_pattern = format!("(?P<{}>{})", name, inner_pattern);

        // For List values with nested groups, compile the regex
        let compiled_regex = if options.contains(&ValueOption::List) {
            let re = Regex::new(&pattern).ok();
            // Only store if there are nested groups
            re.filter(|r| r.captures_len() > 1)
        } else {
            None
        };

        Ok(Self {
            name,
            pattern,
            options,
            template_pattern,
            compiled_regex,
        })
    }

    fn parse_options(opts_str: &str, _line_num: usize) -> Result<ValueOptions, TemplateError> {
        let mut options = HashSet::new();

        // Note that the python implementation strictly requires no spaces between
        // commas in the options. It must be "Required,Filldown" not "Required, Filldown"
        for opt_name in opts_str.split(',') {
            let opt_name = opt_name.trim();
            let opt = ValueOption::parse(opt_name)
                .ok_or_else(|| TemplateError::UnknownOption(opt_name.into()))?;

            if !options.insert(opt) {
                return Err(TemplateError::DuplicateOption(opt_name.into()));
            }
        }

        Ok(options)
    }

    /// Check if this value has a specific option.
    pub fn has_option(&self, opt: ValueOption) -> bool {
        self.options.contains(&opt)
    }

    /// Normalize a regex pattern for Rust compatibility.
    ///
    /// Python's re module treats `\<` and `\>` as literal `<` and `>` since they're
    /// not valid escape sequences. In Rust's regex/fancy-regex, `\<` and `\>` are
    /// word boundary assertions. This function converts them to literal characters.
    fn normalize_pattern(pattern: &str) -> String {
        let mut result = String::with_capacity(pattern.len());
        let mut chars = pattern.chars().peekable();

        while let Some(c) = chars.next() {
            if c == '\\'
                && let Some(&next) = chars.peek()
                && (next == '<' || next == '>')
            {
                // Convert \< to < and \> to >
                result.push(chars.next().unwrap());
                continue;
            }
            result.push(c);
        }

        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_simple_value() {
        let v = ValueDef::parse("Value Interface (\\S+)", 1).unwrap();
        assert_eq!(v.name, "Interface");
        assert_eq!(v.pattern, "(\\S+)");
        assert!(v.options.is_empty());
        assert_eq!(v.template_pattern, "(?P<Interface>\\S+)");
    }

    #[test]
    fn test_parse_value_with_options() {
        let v = ValueDef::parse("Value Required,Filldown Hostname (\\S+)", 1).unwrap();
        assert_eq!(v.name, "Hostname");
        assert!(v.has_option(ValueOption::Required));
        assert!(v.has_option(ValueOption::Filldown));
        assert!(!v.has_option(ValueOption::List));
    }

    #[test]
    fn test_parse_value_with_spaces_in_regex() {
        let v = ValueDef::parse("Value Status (up|down|administratively down)", 1).unwrap();
        assert_eq!(v.name, "Status");
        assert_eq!(v.pattern, "(up|down|administratively down)");
    }

    #[test]
    fn test_invalid_regex() {
        let result = ValueDef::parse("Value Bad ([invalid)", 1);
        assert!(matches!(result, Err(TemplateError::InvalidRegex { .. })));
    }

    #[test]
    fn test_missing_parens() {
        let result = ValueDef::parse("Value Name \\S+", 1);
        assert!(matches!(result, Err(TemplateError::InvalidValue { .. })));
    }

    #[test]
    fn test_normalize_angle_brackets() {
        // \< and \> should be converted to < and >
        let v = ValueDef::parse(r"Value DateTime (\S+\s+\d+\s+\d+|\<no date\>)", 1).unwrap();
        // The pattern should have literal < and > after normalization
        assert!(v.pattern.contains("<no date>"));
        assert!(!v.pattern.contains(r"\<"));
    }
}
