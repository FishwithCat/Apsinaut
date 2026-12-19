//! Daily barycentric snapshots for one month starting at J2000 noon UTC.
use apsinaut_physics::{BodyId, SolarSystem};

fn main() {
    let mut system = SolarSystem::at(0.);
    println!("elapsed_s,body,x_m,y_m,z_m,vx_m_s,vy_m_s,vz_m_s");
    for day in 0..=30 {
        if day > 0 {
            system.advance(86_400.);
        }
        for body in [BodyId::Sun, BodyId::Earth, BodyId::Moon] {
            let state = system.state(body);
            let [x, y, z] = state.position_m.to_array();
            let [vx, vy, vz] = state.velocity_m_s.to_array();
            println!("{},{body:?},{x},{y},{z},{vx},{vy},{vz}", system.seconds());
        }
    }
}
