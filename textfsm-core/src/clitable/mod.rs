//! CliTable - Index-based template selection for parsing CLI output.
//!
//! CliTable provides automatic template selection based on command/platform
//! attributes, supporting the ntc-templates index format.
//!
//! # Example
//!
//! ```rust,ignore
//! use textfsm_core::{CliTable, HashMap};
//!
//! let cli_table = CliTable::new("templates/index", "templates/")?;
//!
//! let mut attrs = HashMap::new();
//! attrs.insert("Command".into(), "show interfaces".into());
//! attrs.insert("Platform".into(), "cisco_ios".into());
//!
//! let table = cli_table.parse_cmd(cli_output, &attrs)?;
//! ```

mod completion;
mod error;
mod index;
mod table;

pub use completion::expand_completion;
pub use error::CliTableError;
pub use index::{Index, IndexEntry};
pub use table::{Row, TextTable};

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use crate::Template;

/// Index-based template selection and parsing for CLI output.
///
/// `CliTable` is `Send + Sync` and can be safely shared across threads.
pub struct CliTable {
    /// Parsed index file.
    index: Arc<Index>,

    /// Directory containing template files.
    template_dir: PathBuf,

    /// Cache of parsed templates.
    template_cache: RwLock<HashMap<PathBuf, Arc<Template>>>,
}

impl CliTable {
    /// Create a new CliTable from an index file.
    ///
    /// # Arguments
    ///
    /// * `index_path` - Path to the index file (CSV format)
    /// * `template_dir` - Directory containing template files
    pub fn new<P1: AsRef<Path>, P2: AsRef<Path>>(
        index_path: P1,
        template_dir: P2,
    ) -> Result<Self, CliTableError> {
        let index = Index::from_file(index_path)?;
        Ok(Self {
            index: Arc::new(index),
            template_dir: template_dir.as_ref().to_path_buf(),
            template_cache: RwLock::new(HashMap::new()),
        })
    }

    /// Create a CliTable from an already-parsed index.
    pub fn from_index(index: Arc<Index>, template_dir: PathBuf) -> Self {
        Self {
            index,
            template_dir,
            template_cache: RwLock::new(HashMap::new()),
        }
    }

    /// Parse CLI output using attribute-based template selection.
    ///
    /// # Arguments
    ///
    /// * `text` - CLI output to parse
    /// * `attributes` - Key-value pairs for template matching (e.g., "Command", "Platform")
    pub fn parse_cmd(
        &self,
        text: &str,
        attributes: &HashMap<String, String>,
    ) -> Result<TextTable, CliTableError> {
        let entry = self
            .index
            .find_match(attributes)
            .ok_or_else(|| CliTableError::NoMatch(attributes.clone()))?;

        self.parse_with_templates(text, entry.templates())
    }

    /// Parse CLI output with explicit template names.
    pub fn parse_with_templates(
        &self,
        text: &str,
        template_names: &[String],
    ) -> Result<TextTable, CliTableError> {
        if template_names.len() == 1 {
            // Single template - simple case
            let template = self.load_template(&template_names[0])?;
            let mut parser = template.parser();
            let results = parser.parse_text(text)?;
            let header: Vec<String> = template.header().iter().map(|s| s.to_string()).collect();
            Ok(TextTable::from_values(header, results))
        } else {
            // Multiple templates - need to merge results
            self.parse_and_merge(text, template_names)
        }
    }

    /// Find the matching template paths for given attributes.
    pub fn find_templates(
        &self,
        attributes: &HashMap<String, String>,
    ) -> Result<Vec<PathBuf>, CliTableError> {
        let entry = self
            .index
            .find_match(attributes)
            .ok_or_else(|| CliTableError::NoMatch(attributes.clone()))?;

        Ok(entry
            .templates()
            .iter()
            .map(|name| self.template_dir.join(name))
            .collect())
    }

    /// Get the index.
    pub fn index(&self) -> &Index {
        &self.index
    }

    /// Clear the template cache.
    pub fn clear_cache(&self) {
        let mut cache = self.template_cache.write().unwrap();
        cache.clear();
    }

    /// Load a template by name, using the cache.
    fn load_template(&self, name: &str) -> Result<Arc<Template>, CliTableError> {
        let path = self.template_dir.join(name);

        // Check cache first
        {
            let cache = self.template_cache.read().unwrap();
            if let Some(template) = cache.get(&path) {
                return Ok(Arc::clone(template));
            }
        }

        // Load and parse template
        let content = std::fs::read_to_string(&path)
            .map_err(|_| CliTableError::TemplateNotFound(path.clone()))?;
        let template = Template::parse_str(&content)?;
        let template = Arc::new(template);

        // Cache it
        {
            let mut cache = self.template_cache.write().unwrap();
            cache.insert(path, Arc::clone(&template));
        }

        Ok(template)
    }

    /// Parse with multiple templates and merge results.
    fn parse_and_merge(
        &self,
        text: &str,
        template_names: &[String],
    ) -> Result<TextTable, CliTableError> {
        use crate::types::ValueOption;

        // Parse each template and collect results
        let mut all_results: Vec<(Arc<Template>, Vec<Vec<crate::Value>>)> = Vec::new();
        let mut key_columns: std::collections::HashSet<String> =
            std::collections::HashSet::new();

        for name in template_names {
            let template = self.load_template(name)?;
            let mut parser = template.parser();
            let results = parser.parse_text(text)?;

            // Collect key columns from this template
            for value_def in template.values() {
                if value_def.has_option(ValueOption::Key) {
                    key_columns.insert(value_def.name.clone());
                }
            }

            all_results.push((template, results));
        }

        // If only one template or no key columns, just concatenate
        if all_results.len() == 1 || key_columns.is_empty() {
            let (template, results) = all_results.into_iter().next().unwrap();
            let header: Vec<String> = template.header().iter().map(|s| s.to_string()).collect();
            return Ok(TextTable::from_values(header, results));
        }

        // Build unified header
        let mut unified_header: Vec<String> = Vec::new();
        let mut header_index: HashMap<String, usize> = HashMap::new();

        for (template, _) in &all_results {
            for name in template.header() {
                if let std::collections::hash_map::Entry::Vacant(e) = header_index.entry(name.to_string()) {
                    e.insert(unified_header.len());
                    unified_header.push(name.to_string());
                }
            }
        }

        // Merge rows by key values
        let mut merged: HashMap<Vec<String>, Vec<crate::Value>> = HashMap::new();

        for (template, results) in all_results {
            let template_header: Vec<&str> = template.header();

            for row in results {
                // Extract key for this row
                let mut key: Vec<String> = Vec::new();
                for key_col in &key_columns {
                    if let Some(idx) = template_header.iter().position(|h| *h == key_col) {
                        key.push(row.get(idx).map(|v| v.as_string()).unwrap_or_default());
                    } else {
                        key.push(String::new());
                    }
                }

                // Get or create merged row
                let merged_row = merged
                    .entry(key)
                    .or_insert_with(|| vec![crate::Value::Empty; unified_header.len()]);

                // Copy values to unified positions
                for (i, value) in row.into_iter().enumerate() {
                    if !value.is_empty() {
                        let col_name = template_header[i];
                        if let Some(&unified_idx) = header_index.get(col_name) {
                            merged_row[unified_idx] = value;
                        }
                    }
                }
            }
        }

        // Convert to TextTable
        let rows: Vec<Vec<crate::Value>> = merged.into_values().collect();
        let mut table = TextTable::from_values(unified_header, rows);

        // Set superkey for sorting
        let superkey: Vec<String> = key_columns.into_iter().collect();
        table.set_superkey(superkey);

        // Sort by superkey to ensure consistent ordering
        table.sort();

        Ok(table)
    }
}

// Verify Send + Sync
#[cfg(test)]
fn _assert_send_sync() {
    fn assert_send<T: Send>() {}
    fn assert_sync<T: Sync>() {}
    assert_send::<CliTable>();
    assert_sync::<CliTable>();
}

#[cfg(feature = "serde")]
impl CliTable {
    /// Parse CLI output and deserialize directly into typed structs.
    pub fn parse_cmd_into<T>(
        &self,
        text: &str,
        attributes: &HashMap<String, String>,
    ) -> Result<Vec<T>, CliTableError>
    where
        T: serde::de::DeserializeOwned,
    {
        let table = self.parse_cmd(text, attributes)?;
        table.into_deserialize()
    }
}
