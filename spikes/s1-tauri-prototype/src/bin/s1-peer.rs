fn main() -> auriga_s1_topology_probe::ProbeResult<()> {
    auriga_s1_topology_probe::peer::run(|_, _, _| Ok(None))
}
