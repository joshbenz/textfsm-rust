//! # TextFSM
//!
//! A template-based state machine for parsing semi-formatted text.
//!
//! This is a Rust port of [Google's TextFSM](https://github.com/google/textfsm),
//! commonly used for parsing CLI output from network devices.
//!
//! ## Quick Start
//!
//! ```rust
//! use textfsm_rust::Template;
//!
//! let template_str = r#"
//! Value Name (\S+)
//! Value Age (\d+)
//!
//! Start
//!   ^Name: ${Name}, Age: ${Age} -> Record
//! "#;
//!
//! let template = Template::parse_str(template_str).unwrap();
//! let mut parser = template.parser();
//!
//! let input = "Name: Alice, Age: 30\nName: Bob, Age: 25\n";
//! let results = parser.parse_text(input).unwrap();
//!
//! assert_eq!(results.len(), 2);
//! ```
//!
//! ## Template Syntax
//!
//! Templates consist of two sections:
//!
//! 1. **Value definitions** at the top:
//!    ```text
//!    Value [Options] Name (regex)
//!    ```
//!    Options: `Required`, `Filldown`, `Fillup`, `Key`, `List`
//!
//! 2. **State definitions** below (separated by blank line):
//!    ```text
//!    StateName
//!      ^pattern -> Action NewState
//!    ```
//!    Actions: `Next`, `Continue`, `Error`, `Record`, `Clear`, `Clearall`, `NoRecord`
//!
//! ## Example Template
//!
//! ```text
//! Value Required Interface (\S+)
//! Value Filldown Status (up|down)
//! Value IPAddress (\d+\.\d+\.\d+\.\d+)
//!
//! Start
//!   ^Interface: ${Interface} -> Continue
//!   ^  Status: ${Status}
//!   ^  IP: ${IPAddress} -> Record
//! ```

mod error;
mod parser;
mod template;
mod types;

pub use error::{ParseError, TemplateError, TextFsmError};
pub use parser::{Parser, ValueState};
pub use template::{Rule, State, Template, ValueDef};
pub use types::{LineOp, ListItem, RecordOp, Transition, Value, ValueOption, ValueOptions};

/// Result type alias using TextFsmError.
pub type Result<T> = std::result::Result<T, TextFsmError>;
