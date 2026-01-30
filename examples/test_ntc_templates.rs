//! Test runner for ntc-templates compatibility testing.
//!
//! Usage:
//!   cargo run --example test_ntc_templates -- \
//!     --templates /path/to/ntc-templates/ntc_templates/templates \
//!     --tests /path/to/ntc-templates/tests \
//!     --output results.json

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use walkdir::WalkDir;

/// Test results output format.
#[derive(Debug, Serialize)]
struct TestResults {
    total: usize,
    passed: usize,
    failed: usize,
    pass_rate: f64,
    failures: Vec<TestFailure>,
}

#[derive(Debug, Serialize)]
struct TestFailure {
    template: String,
    test_file: String,
    error: String,
}

/// Raw test data from YAML files in ntc-templates.
#[derive(Debug, Deserialize)]
struct RawTestCase {
    #[serde(default)]
    parsed_sample: Vec<HashMap<String, serde_yaml::Value>>,
}

struct Args {
    templates_dir: PathBuf,
    tests_dir: PathBuf,
    output_file: PathBuf,
}

fn parse_args() -> Args {
    let args: Vec<String> = std::env::args().collect();

    let mut templates_dir = None;
    let mut tests_dir = None;
    let mut output_file = None;

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--templates" => {
                templates_dir = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--tests" => {
                tests_dir = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--output" => {
                output_file = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            _ => {
                i += 1;
            }
        }
    }

    Args {
        templates_dir: templates_dir.expect("--templates is required"),
        tests_dir: tests_dir.expect("--tests is required"),
        output_file: output_file.expect("--output is required"),
    }
}

fn main() {
    let args = parse_args();

    println!("Templates directory: {}", args.templates_dir.display());
    println!("Tests directory: {}", args.tests_dir.display());
    println!("Output file: {}", args.output_file.display());

    let mut total = 0;
    let mut passed = 0;
    let mut failures = Vec::new();

    // Find all .textfsm template files
    for entry in WalkDir::new(&args.templates_dir)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.path().extension().map_or(false, |ext| ext == "textfsm"))
    {
        let template_path = entry.path();
        let template_name = template_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("unknown");

        // Find corresponding test files
        // ntc-templates structure: tests/{vendor}/{template_name}/*.yml
        let test_files = find_test_files(&args.tests_dir, template_name);

        for test_file in test_files {
            total += 1;

            match run_single_test(template_path, &test_file) {
                Ok(()) => {
                    passed += 1;
                }
                Err(e) => {
                    failures.push(TestFailure {
                        template: template_name.to_string(),
                        test_file: test_file.display().to_string(),
                        error: e,
                    });
                }
            }
        }
    }

    let failed = total - passed;
    let pass_rate = if total > 0 {
        (passed as f64 / total as f64) * 100.0
    } else {
        0.0
    };

    let results = TestResults {
        total,
        passed,
        failed,
        pass_rate,
        failures,
    };

    // Print summary
    println!("\n========================================");
    println!(" Test Results");
    println!("========================================");
    println!("Total:     {}", total);
    println!("Passed:    {}", passed);
    println!("Failed:    {}", failed);
    println!("Pass Rate: {:.1}%", pass_rate);
    println!("========================================\n");

    // Write results to JSON file
    let json = serde_json::to_string_pretty(&results).expect("failed to serialize results");
    fs::write(&args.output_file, json).expect("failed to write output file");

    println!("Results written to {}", args.output_file.display());
}

fn find_test_files(tests_dir: &PathBuf, template_name: &str) -> Vec<PathBuf> {
    let mut test_files = Vec::new();

    // ntc-templates test structure: tests/{vendor}/{template_name}/*.yml
    // Template name format: {vendor}_{os}_{command}.textfsm
    for entry in WalkDir::new(tests_dir)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| {
            e.path().extension().map_or(false, |ext| ext == "yml" || ext == "yaml")
        })
    {
        let path = entry.path();
        // Check if this test file is for our template
        if let Some(parent) = path.parent() {
            if let Some(dir_name) = parent.file_name().and_then(|s| s.to_str()) {
                if dir_name == template_name {
                    test_files.push(path.to_path_buf());
                }
            }
        }
    }

    test_files
}

fn run_single_test(template_path: &std::path::Path, test_file: &PathBuf) -> Result<(), String> {
    // Read template
    let template_content = fs::read_to_string(template_path)
        .map_err(|e| format!("failed to read template: {}", e))?;

    // Read test file
    let test_content = fs::read_to_string(test_file)
        .map_err(|e| format!("failed to read test file: {}", e))?;

    // Parse test YAML
    let test_data: RawTestCase = serde_yaml::from_str(&test_content)
        .map_err(|e| format!("failed to parse test YAML: {}", e))?;

    // Get raw input from the .raw file (same name as .yml but with .raw extension)
    let raw_file = test_file.with_extension("raw");
    let raw_input = fs::read_to_string(&raw_file)
        .map_err(|e| format!("failed to read raw file: {}", e))?;

    // TODO: Implement actual parsing
    // 1. Parse the template using textfsm_rs::Template::parse_str(&template_content)
    // 2. Create a parser and parse the raw input
    // 3. Compare results with test_data.parsed_sample

    // Placeholder - implement your parsing logic here
    let _template = textfsm_rs::Template::parse_str(&template_content)
        .map_err(|e| format!("failed to parse template: {}", e))?;

    // let mut parser = template.parser();
    // let results = parser.parse_text(&raw_input)
    //     .map_err(|e| format!("failed to parse input: {}", e))?;

    // Compare results with expected
    // if results != test_data.parsed_sample {
    //     return Err("output mismatch".to_string());
    // }

    // For now, just check that the template parses
    let _ = raw_input;
    let _ = test_data;

    Ok(())
}
