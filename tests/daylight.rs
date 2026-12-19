//! GPU acceptance test for the fixed-camera daylight sequence.
use std::{fs, io::ErrorKind, process::Command};

#[test]
#[ignore = "requires a graphics adapter with Bevy render support"]
fn daylight_at_fixed_cameras() {
    let views = ["globe", "orbit", "approach", "landed", "ascent"];
    let times = ["dawn", "noon", "dusk", "night"];
    let path = |view, time| format!("target/daylight/{view}-{time}.png");
    for view in views {
        for time in times {
            if let Err(e) = fs::remove_file(path(view, time)) {
                assert_eq!(e.kind(), ErrorKind::NotFound);
            }
        }
    }
    assert!(
        Command::new(env!("CARGO_BIN_EXE_apsinaut"))
            .arg("--capture-daylight")
            .status()
            .unwrap()
            .success()
    );
    for view in views {
        let [dawn, noon, dusk, night] = times.map(|time| {
            let image = image::open(path(view, time)).unwrap().to_luma8();
            assert_eq!(image.dimensions(), (1280, 800));
            image.as_raw().iter().map(|&v| f64::from(v)).sum::<f64>() / (1280. * 800.)
        });
        // Wide margins in 8-bit luma tolerate GPU sampling differences.
        // Africa is sunlit at Wenchang dusk and dark at Wenchang dawn.
        if view == "globe" {
            assert!(dusk > dawn + 15., "globe did not rotate into daylight");
        } else {
            assert!(noon > dawn.max(dusk) + 25., "{view} missing daylight");
            assert!(dawn.min(dusk) > night + 10., "{view} missing twilight");
            assert!(night < 30., "{view} retains daylight at night");
        }
    }
}
