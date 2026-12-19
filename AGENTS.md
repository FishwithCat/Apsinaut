# Apsinaut Development Guide

This guide applies to the entire repository. Write project documentation and code identifiers in English. Respond in the user's language unless they request otherwise.

## Project goals

Apsinaut is a spaceflight simulator built with Rust and Bevy. Use real-world observations to model Earth's terrain and the lunar surface in a low-poly style. When simplifying meshes, preserve features that affect flight and landing or help users recognize the terrain.

## Architecture and simulation

- Organize Bevy plugins by responsibility. Separate orbital and flight dynamics, celestial bodies and terrain, and camera and rendering systems. Keep core physics testable without a renderer.
- Advance physics at a fixed timestep. Interpolate between consecutive simulation states when rendering. During time acceleration, limit the integration step and compare trajectory errors over equal intervals of simulated time.
- Use SI units in the simulation. Express length in meters, time in seconds, mass in kilograms, and angles in radians. Document units, reference frames, origins, and axis directions at API boundaries. Specify the epoch for orbital data.
- Store large-scale positions and velocities in double precision. Compute positions relative to the render origin in double precision before converting them to the precision Bevy requires for rendering. Shifting the render origin must leave the physical state unchanged.

## Earth and lunar terrain

- Prefer digital elevation models (DEMs) for Earth. Preserve coastlines, ridgelines, and major elevation changes. For the Moon, prefer lunar altimetry data and preserve crater rims, crater floors, and the outlines of lunar maria.
- Record each dataset's source URL, version, license, attribution requirements, resolution, latitude and longitude conventions, elevation datum, and processing steps. Confirm that the license permits redistribution before committing data or derived assets.
- Make coordinate conversion, resampling, tiling, and mesh simplification reproducible. Mark gaps in the source data and identify procedurally generated terrain so readers can distinguish measured elevations from estimates.
- Use distinct silhouettes, flat shading, and a restrained color palette. If distant views exaggerate terrain height, apply the effect only in the renderer and smoothly restore true scale as the camera approaches the surface.
- Adjust the level of detail (LOD) from orbit to the surface. Check tile boundaries, longitude seams, and polar regions for visible cracks during LOD transitions. At landing sites, verify that the visible terrain matches the collision surface.

## Development and verification

- When changing simulation logic, add relevant tests for unit conversions, coordinate round trips, conserved orbital quantities, or landing detection. Document the tolerance for each numerical assertion and explain why it is appropriate.
- When changing terrain or rendering, use fixed locations and camera settings to check views from orbit, during approach, and at touchdown. Record the scenarios and any issues observed.
- Once the Rust project exists, run the following checks before committing Rust changes. Report any checks you could not run and explain why.
