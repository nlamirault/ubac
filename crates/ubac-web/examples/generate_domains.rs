// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Writes the domain files of `data/domains` from the daily dump of OpenSkiData: `make domains`.
//! The work is in `src/openskidata.rs`.
use ubac_web::openskidata::Generator;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let generator = Generator::for_repository();
    let written = generator.run().await?;
    for domain in &written {
        println!(
            "{:<24} {:>4} ways {:>6.1} km of pistes {:>7} bytes  skimap.org: {}",
            domain.slug,
            domain.ways,
            domain.piste_km,
            domain.bytes,
            domain.skimap.as_deref().unwrap_or("none")
        );
    }
    println!(
        "{} domain files written in {}",
        written.len(),
        generator.output_dir.display()
    );
    Ok(())
}
