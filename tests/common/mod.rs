use std::process::Command;

/// Keep the pinning of acceptance inputs outside the game. An interactive
/// session's cached downloads must never change a reference image.
pub fn offline_capture() -> Command {
    assert!(
        Command::new("python3")
            .arg("tools/prepare_ascent.py")
            .status()
            .expect("Python 3 is required for the GPU fixture")
            .success()
    );
    let mut capture = Command::new(env!("CARGO_BIN_EXE_apsinaut"));
    capture
        .env("APSINAUT_OFFLINE", "1")
        .env("APSINAUT_DEM_CACHE", "target/acceptance-dem")
        .env_remove("APSINAUT_BASE_GLOBE");
    capture
}
