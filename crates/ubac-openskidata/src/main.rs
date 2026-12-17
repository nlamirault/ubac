// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Writes the domain files of `data/domains` from the daily dump of OpenSkiData: `make domains`.
//! The work is in `src/lib.rs`.
use ubac_openskidata::Generator;

/// A key figure in the report, or a question mark when the dump did not give it.
fn figure(value: Option<impl ToString>) -> String {
    value.map_or_else(|| "?".to_owned(), |value| value.to_string())
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let generator = Generator::for_repository();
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
