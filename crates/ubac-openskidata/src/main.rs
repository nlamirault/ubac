// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Writes the domain files of `data/domains` from the daily dump of OpenSkiData: `make domains`.
//! The work is in `src/lib.rs`.
use ubac_openskidata::Generator;
use ubac_openskidata::catalogue::EUROPE;

/// A key figure in the report, or a question mark when the dump did not give it.
fn figure(value: Option<impl ToString>) -> String {
    value.map_or_else(|| "?".to_owned(), |value| value.to_string())
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let generator = Generator::for_repository();
    // `ubac-openskidata stations [FR,ES,…]`: the catalogue of the stations, `make stations`.
    let mut arguments = std::env::args().skip(1);
    let command = arguments.next();
    // `ubac-openskidata catalogue-domains`: the domain of every station of the catalogue, out
    // of git: `make domains-catalogue`.
    if command.as_deref() == Some("catalogue-domains") {
        let (written, left_out) = generator.write_catalogue_domains().await?;
        let bytes: usize = written.iter().map(|domain| domain.bytes).sum();
        let km: f64 = written.iter().map(|domain| domain.piste_km).sum();
        let largest = written.iter().max_by_key(|domain| domain.bytes);
        println!(
            "{} domain files written, {bytes} bytes, {km:.0} km of pistes, {} stations left out",
            written.len(),
            left_out.len()
        );
        if let Some(largest) = largest {
            println!("the largest: {} with {} bytes", largest.slug, largest.bytes);
        }
        for reason in &left_out {
            println!("left out: {reason}");
        }
        return Ok(());
    }
    if command.as_deref() == Some("stations") {
        let wanted = arguments.next().map(|list| list.to_ascii_uppercase());
        let countries: Vec<&str> = wanted
            .as_deref()
            .map_or_else(|| EUROPE.to_vec(), |list| list.split(',').collect());
        let found = generator.write_stations(&countries).await?;
        for (country, stations) in &found.stations {
            println!("{country} {:>5} stations", stations.len());
        }
        let total: usize = found.stations.values().map(Vec::len).sum();
        println!(
            "{total} stations of {} countries written, {} ski areas left out, {} stations \
             without the figures of a domain",
            found.stations.len(),
            found.skipped.len(),
            found.without_figures.len()
        );
        for (name, reason) in &found.skipped {
            println!("left out: {name} ({reason:?})");
        }
        for reason in &found.without_figures {
            println!("without figures: {reason}");
        }
        return Ok(());
    }
    let written = generator.run().await?;
    for domain in &written {
        println!(
            "{:<24} {:>4} ways {:>6.1} km of pistes  {:>5} m to {:>5} m  {:>3} lifts {:>7} bytes  \
             skimap.org: {}",
            domain.slug,
            domain.ways,
            domain.piste_km,
            figure(domain.figures.bottom_m),
            figure(domain.figures.top_m),
            figure(domain.figures.lifts),
            domain.bytes,
            domain.skimap.as_deref().unwrap_or("none")
        );
    }
    println!(
        "{} domain files written in {}",
        written.len(),
        generator.output_dir.display()
    );
    match written
        .first()
        .and_then(|domain| domain.dump_built_at.as_ref())
    {
        Some(built_at) => println!("each one dated by its dump, built at {}", built_at.as_str()),
        None => println!("none is dated: the build of the dump is not known"),
    }
    Ok(())
}
