use std::process::Command;

#[test]
fn summary_prints_the_three_sections() {
    let binary = env!("CARGO_BIN_EXE_scratchpad");
    let output = Command::new(binary)
        .args(["summary", "../../examples/checkout.md"])
        .output()
        .expect("run the summary subcommand");
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "{text}");
    assert!(text.contains("Objective"), "{text}");
    assert!(text.contains("Open dead ends"), "{text}");
    assert!(text.contains("Last run"), "{text}");
}
