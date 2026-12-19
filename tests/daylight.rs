//! GPU acceptance test for the fixed-camera daylight sequence.
mod common;
use std::{fs, io::ErrorKind};

fn check_atlantic_haze(image: &image::RgbImage) {
    // West of Africa, sample along the limb so the radial gradient is small.
    // Gray haze adds red even where the blue depth tint changes very little.
    let mut total = 0;
    for y in 320..452 {
        for x in 330..370 {
            let red = image.get_pixel(x, y)[0];
            total += u32::from(red.abs_diff(image.get_pixel(x, y + 8)[0]));
        }
    }
    // Eight pixels span part of a facet. The mean change was 5.5 levels
    // on mesh chords and 0.6 at sea level. Allow for 8-bit GPU rounding.
    let mean = f64::from(total) / (40. * 132.);
    assert!(
        mean < 2.,
        "visible ocean facets in atmospheric haze: {mean}"
    );
}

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
        common::offline_capture()
            .arg("--capture-daylight")
            .status()
            .unwrap()
            .success()
    );
    for view in views {
        let [dawn, noon, dusk, night] = times.map(|time| {
            let image = image::open(path(view, time)).unwrap();
            if view == "globe" && time == "dusk" {
                check_atlantic_haze(&image.to_rgb8());
            }
            let image = image.to_luma8();
            assert_eq!(image.dimensions(), (1280, 800));
            if view == "landed" && matches!(time, "noon" | "night") {
                // Clear sky above the Wenchang horizon. Compare neighbors
                // four pixels apart to exclude the smooth daylight gradient.
                // 60 luma levels leaves ample room for GPU rounding.
                let peaks = (0..240)
                    .flat_map(|y| (0..1276).map(move |x| (x, y)))
                    .filter(|&(x, y)| {
                        image.get_pixel(x, y)[0].saturating_sub(image.get_pixel(x + 4, y)[0]) > 60
                    })
                    .count();
                if time == "night" {
                    assert!(peaks > 100, "missing night stars");
                } else {
                    assert_eq!(peaks, 0, "stars visible in daylight");
                }
            }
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
