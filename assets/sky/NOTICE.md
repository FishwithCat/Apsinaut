# Star map credits

Adapted from [Deep Star Maps 2020, NASA Scientific Visualization Studio, no. 4851](https://science.nasa.gov/svs/deep-star-maps-2020/).
Credit NASA Goddard Space Flight Center, Ernie Wright (USRA), the Gaia team
and ESA. NASA combined Hipparcos-2, Tycho-2 and Gaia DR2 with cross-checks
and additions from Yale, XHIP and UCAC3. The Milky Way traces the density
and colors of cataloged stars. The source is a visualization of observations.

The [NASA Media Usage Guidelines](https://www.nasa.gov/nasa-brand-center/images-and-media/)
allow factual use of NASA imagery and textures in informational computer
simulations. The SVS release lists no third-party copyright restriction on
these two maps. Retain the source credit when distributing the adapted maps
or rendered views. Do not imply NASA endorsement. Apsinaut supplies the
display processing and exposure model.

## Inputs and projection

Both inputs are linear RGB half-float OpenEXR images, 4096 × 2048
(0.087890625° per pixel). They use the celestial plate carrée projection
in geocentric ICRF/J2000 axes. Right ascension increases leftward from
0 h at the center to 12 h at the seam. Declination runs from +90° at
the top to −90° at the bottom. These are directions at infinity with
no distance or elevation datum. NASA filled two Gaia gaps using UCAC3.

- [hiptyc_2020_4k.exr](https://assets.science.nasa.gov/content/dam/science/cds/svs/a000000/a004800/a004851/hiptyc_2020_4k.exr)
  supplies the bright stars. Find 3 × 3 local maxima above 0.025 in the
  brightest channel, wrapping across the right ascension seam. Merge
  eight-connected flat peaks at their centroid and refine isolated peaks
  with a brightness-weighted centroid. Subtract 0.025 from the peak and
  scale RGB by the same ratio. Estimate halo strength from the plateau
  area multiplied by the cosine of declination, ramping from zero at one
  equivalent equatorial pixel to full strength at eleven.
  The resulting 83,470 points approximate the display map. Close pairs
  may merge and saturated colors and magnitudes cannot be recovered.
- [milkyway_2020_4k.exr](https://assets.science.nasa.gov/content/dam/science/cds/svs/a000000/a004800/a004851/milkyway_2020_4k.exr)
  excludes the bright-star layer. Average 2 × 2 blocks in linear RGB
  and scale by 0.24 for `milkyway.png` at 2048 × 1024. Average each
  polar row across right ascension, then encode 8-bit sRGB.

`stars.bin` stores one eight-byte record per point. The first two
little-endian unsigned 16-bit values encode normalized map coordinates
u and v over 0–65535. The remaining four bytes encode the square roots
of linear RGB and the halo strength over 0–255.

## Rebuild

Run `uv run tools/build_sky.py` from the repository root. The
[builder](../../tools/build_sky.py) caches the two inputs in
`target/starmap/`, verifies their SHA-256 hashes and writes both outputs.
Rebuild the Rust binary to embed the updated star points.
