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

## Global inputs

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

## Rebuild the global assets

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
0.5 m scales. This color pattern is independent of the geometric relief
described below.

## Copernicus regional elevations

The [SLDEM2015](https://pgda.gsfc.nasa.gov/products/54) layer combines
LRO LOLA laser altimetry and SELENE (Kaguya) Terrain Camera stereo data.
Credit the NASA Goddard LOLA team and the SELENE Terrain Camera team.
The [USGS catalog record](https://astrogeology.usgs.gov/search/map/moon_lro_lola_selene_kaguya_tc_dem_merge_60n60s_59m)
identifies the merged DEM as public domain, allowing redistribution.
Retain this credit with the crop and cite the paper requested by the
data provider, [Barker, M. K., Mazarico, E., Neumann, G. A., Zuber, M. T.,
Haruyama, J. and Smith, D. E. (2016), A new lunar digital elevation model
from the Lunar Orbiter Laser Altimeter and SELENE Terrain Camera, Icarus
273, 346–355](https://doi.org/10.1016/j.icarus.2015.07.039).

The [source JP2](https://imbrium.mit.edu/DATA/SLDEM2015/TILES/JP2/SLDEM2015_512_00N_30N_315_360.JP2)
is version 2.0 dated 2015-07-15, PDS dataset LRO-L-LOLA-4-GDR-V1.0.
See the [PDS label](https://imbrium.mit.edu/DATA/SLDEM2015/TILES/JP2/SLDEM2015_512_00N_30N_315_360_JP2.LBL)
and [auxiliary XML](https://imbrium.mit.edu/DATA/SLDEM2015/TILES/JP2/SLDEM2015_512_00N_30N_315_360_AUX.XML).
Pixel centers run east from 315° to 360° E and south from 30° to 0° N
in a simple cylindrical projection, planetocentric latitude, mean Earth /
polar axis frame of DE421. There are 512 posts per degree (59.2 m
north-south). Each signed code represents 0.5 m above the 1,737,400 m
reference sphere. The merged grid has no per-post source or gap mask.

```sh
mkdir -p target/moon-source
file=SLDEM2015_512_00N_30N_315_360.JP2
curl -fL "https://imbrium.mit.edu/DATA/SLDEM2015/TILES/JP2/$file" -o "target/moon-source/$file"
uv run --python 3.12 --with-requirements tools/requirements.txt tools/build_lunar_tile.py
```

The [builder](../../tools/build_lunar_tile.py) verifies the SHA-256 digest
and crops 2048 × 2048 native posts between 337.875° and 341.875° E,
7.625° and 11.625° N. It rejects the missing code −32768. No gaps were
found. Each row starts with an absolute code followed by signed differences
in little-endian i16 format. Zlib compression yields `copernicus.zlib`.

At runtime each successive level averages 2 × 2 posts down to a 64 × 64
grid. Sampling interpolates bilinearly within levels and linearly between
levels in log spacing. The local DEM fades into the global field over the
outer 0.25° and as mesh spacing increases from 16 to 64 native posts.

## Generated relief

[Procedural displacement](../../src/moon/regolith.rs) adds rolling terrain
and small bowl-shaped craters with raised rims. The field uses body-fixed
Cartesian coordinates and deterministic lattice seeds. Its scales are
2, 5, 13 and 32 m inside the regional survey. Additional 80, 200, 500
and 1,250 m bands fade in outside the survey. Bands fade out as mesh
spacing grows. These features affect both the visible mesh and ground
contact. Their shapes and locations are illustrative. The window title
flags generated relief at the camera subpoint.
