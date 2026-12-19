# Moon terrain credits

Adapted from the [NASA Scientific Visualization Studio CGI Moon Kit, no. 4720](https://science.nasa.gov/svs/cgi-moon-kit/).
Credit NASA Goddard Space Flight Center, Ernie Wright, the Lunar Reconnaissance
Orbiter Laser Altimeter (LOLA) team and the Lunar Reconnaissance Orbiter
Camera (LROC) team at Arizona State University.

The [NASA Media Usage Guidelines](https://www.nasa.gov/nasa-brand-center/images-and-media/)
permit reuse of NASA map and 3D data in informational computer simulations.
The kit identifies no third-party copyright restriction on these two maps.
Distribute these adapted assets and simulation views with the source credit
above. Do not imply NASA endorsement or use NASA insignia. The processing,
simplification and rendering are Apsinaut's.

## Inputs

Both maps use a global cylindrical grid centered at 0° longitude. Read
pixel centers from west to east (−180° to +180°) and from north to south
(+90° to −90°), with planetocentric latitude and east-positive longitude.
The TIFFs lack embedded georeferencing. The mapping follows the kit.

- [LOLA LDEM 16, unsigned TIFF](https://assets.science.nasa.gov/content/dam/science/cds/svs/a000000/a004700/a004720/ldem_16_uint.tif)
  is the spring 2019 gridded product at 5760 × 2880, 16 cells per degree.
  Subtract 20,000 from each code and halve it for meters relative to the
  1,737,400 m reference sphere. Negative heights include crater floors.
  The grid has no per-cell mask of laser returns or upstream interpolation.
  The build rejects out-of-range values and does no gap filling.
- [LROC WAC 2019 RGB TIFF](https://assets.science.nasa.gov/content/dam/science/cds/svs/a000000/a004700/a004720/lroc_color_poles_2k.tif)
  is the 2048 × 1024 color map, 5.689 pixels per degree. It supplies color
  only. The kit adjusts the WAC mosaic for display, repairs small gaps
  and fills polar regions beyond ±70° with monochrome LOLA albedo.
  Colors are illustrative and have no elevation datum.

## Rebuild

From the repository root, download the original TIFFs and run the
[builder](../../tools/build_moon.py). It pins both inputs by SHA-256.

```sh
mkdir -p target/moon-source
base=https://assets.science.nasa.gov/content/dam/science/cds/svs/a000000/a004700/a004720
for file in ldem_16_uint.tif lroc_color_poles_2k.tif
do
    curl -fL "$base/$file" -o "target/moon-source/$file"
done
uv run --python 3.12 --with-requirements tools/requirements.txt tools/build_moon.py
```

The builder selects high and low posts from 1.5° cells spanning over
1,300 m of relief. It thins closely spaced anchors and fills the remaining
area with a jittered Fibonacci sphere (seed 42). The shared convex hull
and [LOD2 baker](../../tools/build_lod.py) use nearest-cell heights rounded to
meters and RGB sampled at face centers. All triangles are dry. The mesh
has 121,446 vertices, 242,888 faces and 119,013 reversible collapses.
A 2,400 px minimum focal length preserves extra detail in the global view.

For `relief.zlib`, average each 2 × 2 elevation block and store the nearest
multiple of 4 m as a signed little-endian i16 code in row order, then zlib
compress. The renderer bilinearly samples this 2880 × 1440 grid, wraps
longitude and blends the last half-cell to each polar row's mean. Close
to the camera the shader adds procedural brightness variation at 8 m and
0.5 m scales. This pattern never displaces the mesh. Surface geometry
between measured cells is interpolated and small craters can be lost.
