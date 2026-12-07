use std::path::Path;
use std::process::Command;

/// Compiles the TypeScript frontend (frontend/src) with webpack into assets/js.
fn main() {
    for path in [
        "frontend/src",
        "package.json",
        "package-lock.json",
        "tsconfig.json",
        "webpack.config.js",
    ] {
        println!("cargo:rerun-if-changed={path}");
    }

    if !Path::new("node_modules").exists() {
        npm(&["ci"]);
    }

    let mode = if std::env::var("PROFILE").as_deref() == Ok("release") {
        "production"
    } else {
        "development"
    };
    npm(&["run", "build", "--", "--mode", mode]);
}

fn npm(args: &[&str]) {
    let status = Command::new("npm")
        .args(args)
        .status()
        .unwrap_or_else(|e| panic!("Failed to run npm (is Node.js installed?): {e}"));
    if !status.success() {
        panic!("`npm {}` failed with {status}", args.join(" "));
    }
}
