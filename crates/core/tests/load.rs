//! Load test: a working folder with tens of thousands of invoices.
//!
//! The full run is ignored by default:
//! `cargo test -p invoice-core --release --test load -- --ignored --nocapture`.
//! The smoke test runs the same steps on a small folder, without timing them.

#[path = "common/eml.rs"]
mod eml;
#[path = "common/load_gen.rs"]
mod load_gen;

use std::collections::HashMap;
use std::fs;
use std::ops::ControlFlow::Continue;
use std::path::Path;
use std::time::{Duration, Instant};

use invoice_core::{Facet, Filter, Index, Row, ScanReport, scan};
use load_gen::{CUSTOMERS, Expected, SUPPLIERS, TEXT_QUERY};

/// Limits for 50,000 invoices; to be met in release builds.
const OPEN_LIMIT: Duration = Duration::from_secs(2);
const FILTER_LIMIT: Duration = Duration::from_millis(200);

/// Each operation is timed this many times and the worst is kept.
const RUNS: usize = 5;

const PAGE: u32 = 100;

struct Size {
    files: usize,
    flags: usize,
    /// Files changed, added and deleted before the incremental scan.
    changes: usize,
}

#[test]
fn small_folder_is_indexed_and_queried_correctly() {
    run(Size {
        files: 300,
        flags: 50,
        changes: 10,
    });
}

#[test]
#[ignore = "slow: run with --release -- --ignored"]
fn fifty_thousand_files_stay_fast() {
    let slow = run(Size {
        files: 50_000,
        flags: 500,
        changes: 100,
    });
    assert!(slow.is_empty(), "over the limit: {slow:#?}");
}

#[test]
fn small_folder_of_messages_is_indexed_and_queried_correctly() {
    run_messages(300);
}

/// The limits are those of the invoices saved as files.
#[test]
#[ignore = "slow: run with --release -- --ignored"]
fn five_thousand_messages_stay_fast() {
    let slow = run_messages(5_000);
    assert!(slow.is_empty(), "over the limit: {slow:#?}");
}

/// Times queries, printing each as it is measured.
#[derive(Default)]
struct Timings {
    slow: Vec<String>,
}

impl Timings {
    fn measure<T>(&mut self, name: &str, limit: Duration, mut operation: impl FnMut() -> T) -> T {
        let mut worst = Duration::ZERO;
        let mut result = None;
        for _ in 0..RUNS {
            let start = Instant::now();
            let value = operation();
            worst = worst.max(start.elapsed());
            result = Some(value);
        }
        println!("{name:<40} {:>10.1} {:>10}", ms(worst), limit.as_millis());
        if worst >= limit {
            self.slow.push(format!("{name}: {:.1} ms", ms(worst)));
        }
        result.unwrap()
    }
}

fn ms(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1000.0
}

/// Bytes taken by the database with its journal files.
fn index_size(db: &Path) -> u64 {
    ["", "-wal", "-shm"]
        .iter()
        .map(|suffix| {
            let mut name = db.as_os_str().to_owned();
            name.push(suffix);
            fs::metadata(name).map_or(0, |m| m.len())
        })
        .sum()
}

/// Scans, checking there are no errors and printing the time taken. `peak`
/// follows the size of the database.
fn timed_scan(name: &str, root: &Path, index: &Index, db: &Path, peak: &mut u64) -> ScanReport {
    let start = Instant::now();
    let report = scan(root, index, &mut |progress| {
        if progress.done % 500 == 0 || progress.done == progress.total {
            *peak = (*peak).max(index_size(db));
        }
        Continue(())
    })
    .unwrap();
    let elapsed = start.elapsed();
    *peak = (*peak).max(index_size(db));

    let files = report.added + report.updated + report.unchanged;
    println!(
        "{name}: {:.2} s, {:.0} files/s",
        elapsed.as_secs_f64(),
        files as f64 / elapsed.as_secs_f64()
    );
    assert_eq!(report.errors, []);
    assert_eq!(report.skipped_not_invoice, 0);
    assert!(!report.interrupted);
    report
}

/// Generates the folder, indexes it and checks the answers. Returns the
/// queries over their limit, which only the full run cares about.
fn run(size: Size) -> Vec<String> {
    // Removed when dropped, also if an assertion fails.
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("fatture");
    let db = temp.path().join("index.sqlite");

    let expected = load_gen::write(&root, size.files).unwrap();
    let total = expected.invoices;
    println!("\n{} files, {total} invoices", size.files);

    let mut peak = 0;
    let index = Index::open(&db).unwrap();
    let report = timed_scan("first scan", &root, &index, &db, &mut peak);
    assert_eq!(report.added, size.files as u64);
    assert_eq!(index.count(&Filter::default()).unwrap(), total);
    drop(index);

    let report = {
        let index = Index::open(&db).unwrap();
        timed_scan("second scan, no changes", &root, &index, &db, &mut peak)
    };
    assert_eq!(report.unchanged, size.files as u64);
    assert_eq!((report.added, report.updated, report.removed), (0, 0, 0));

    let mut timings = Timings::default();
    println!("\n{:<40} {:>10} {:>10}", "operation", "ms", "limit ms");
    check_queries(&db, &expected, &size, &mut timings);

    let index = Index::open(&db).unwrap();
    check_incremental(&root, &index, &db, &expected, &size, &mut peak);
    println!(
        "peak index size on disk: {:.1} MiB, at rest: {:.1} MiB",
        peak as f64 / (1 << 20) as f64,
        {
            drop(index);
            index_size(&db) as f64 / (1 << 20) as f64
        }
    );
    timings.slow
}

/// Like `run`, with each invoice file attached to a message of its own.
fn run_messages(files: usize) -> Vec<String> {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("fatture");
    let db = temp.path().join("index.sqlite");
    let expected = load_gen::write(&root, files).unwrap();
    for file in 0..files {
        let path = root.join(load_gen::relative_path(file));
        let attached = eml::attachment("fattura.xml", &fs::read(&path).unwrap());
        fs::write(
            path.with_extension("eml"),
            eml::message("", "b", &[attached]),
        )
        .unwrap();
        fs::remove_file(path).unwrap();
    }
    println!("\n{files} messages, {} invoices", expected.invoices);

    let mut peak = 0;
    let index = Index::open(&db).unwrap();
    let report = timed_scan("first scan", &root, &index, &db, &mut peak);
    assert_eq!(report.added, files as u64);
    let report = timed_scan("second scan, no changes", &root, &index, &db, &mut peak);
    assert_eq!(report.unchanged, files as u64);
    drop(index);

    let mut timings = Timings::default();
    let size = Size {
        files,
        flags: 50,
        changes: 0,
    };
    println!("\n{:<40} {:>10} {:>10}", "operation", "ms", "limit ms");
    check_queries(&db, &expected, &size, &mut timings);
    timings.slow
}

fn check_queries(db: &Path, expected: &Expected, size: &Size, timings: &mut Timings) {
    let total = expected.invoices;
    let page = |n: u64| n.min(u64::from(PAGE)) as usize;

    let first_page = timings.measure("open + first page", OPEN_LIMIT, || {
        let index = Index::open(db).unwrap();
        index.query(&Filter::default(), PAGE, 0).unwrap()
    });
    assert_eq!(first_page.len(), page(total));
    let newest = &first_page[0].summary;
    assert_eq!(
        (
            newest.date.unwrap().to_string(),
            newest.number.clone(),
            newest.supplier.name.clone()
        ),
        expected.newest
    );

    let index = Index::open(db).unwrap();
    let all = Filter::default();

    // Times `count` and the first page of a filter, and checks their sizes.
    let filtered = |timings: &mut Timings, name: &str, filter: &Filter, matching: u64| {
        let count = timings.measure(&format!("count, {name}"), FILTER_LIMIT, || {
            index.count(filter).unwrap()
        });
        assert_eq!(count, matching, "{name}");
        let rows = timings.measure(&format!("query, {name}"), FILTER_LIMIT, || {
            index.query(filter, PAGE, 0).unwrap()
        });
        assert_eq!(rows.len(), page(matching), "{name}");
        rows
    };

    filtered(timings, "no filter", &all, total);

    let year = Filter {
        year: Some(2023),
        ..Filter::default()
    };
    let rows = filtered(timings, "year", &year, expected.year(2023));
    assert!(rows.iter().all(|r| date_of(r).starts_with("2023-")));

    let month = Filter {
        month: Some(3),
        year: Some(2024),
        ..Filter::default()
    };
    let rows = filtered(timings, "one month", &month, expected.month(2024, 3));
    assert!(rows.iter().all(|r| date_of(r).starts_with("2024-03-")));

    let (supplier_id, supplier_count) = expected.busiest_supplier();
    let supplier = Filter {
        supplier_id: Some(supplier_id.clone()),
        ..Filter::default()
    };
    let rows = filtered(timings, "supplier", &supplier, supplier_count);
    assert!(
        rows.iter()
            .all(|r| r.summary.supplier.vat_id.as_ref() == Some(&supplier_id))
    );

    let text = Filter {
        text: Some(TEXT_QUERY.to_owned()),
        ..Filter::default()
    };
    assert!(expected.text_matches > 0 && expected.text_matches < total);
    filtered(timings, "two words of text", &text, expected.text_matches);

    let nothing = Filter {
        text: Some("parolainesistente".to_owned()),
        ..Filter::default()
    };
    filtered(timings, "text matching nothing", &nothing, 0);

    let last = u32::try_from(total - u64::from(PAGE)).unwrap();
    let rows = timings.measure("query, last page", FILTER_LIMIT, || {
        index.query(&all, PAGE, last).unwrap()
    });
    assert_eq!(rows.len(), PAGE as usize);

    let years = timings.measure("years", FILTER_LIMIT, || index.years().unwrap());
    assert_eq!(years, [2025, 2024, 2023, 2022, 2021]);
    let months = timings.measure("months of one year", FILTER_LIMIT, || {
        index.months(2023).unwrap()
    });
    assert_eq!(months, (1..=12).collect::<Vec<_>>());

    let sum = |facets: &[Facet]| facets.iter().map(|f| f.count).sum::<u64>();
    let suppliers = timings.measure("suppliers", FILTER_LIMIT, || {
        index.suppliers(&all, None).unwrap()
    });
    assert_eq!(suppliers.len(), expected.active_suppliers());
    assert!(suppliers.len() <= SUPPLIERS);
    assert_eq!(sum(&suppliers), total);
    let found = timings.measure("suppliers, searching a prefix", FILTER_LIMIT, || {
        index.suppliers(&all, Some("elettr")).unwrap()
    });
    assert_eq!(found, named(&suppliers, "elettr"));

    let customers = timings.measure("customers", FILTER_LIMIT, || {
        index.customers(&all, None).unwrap()
    });
    assert_eq!(customers.len(), CUSTOMERS);
    assert_eq!(sum(&customers), total);
    let found = timings.measure("customers, searching a prefix", FILTER_LIMIT, || {
        index.customers(&all, Some("nicol")).unwrap()
    });
    assert_eq!(found, named(&customers, "nicol"));

    // Flags spread evenly over the list. A flag belongs to a file, so a batch
    // makes all its invoices flagged.
    let rows = index.query(&all, u32::try_from(total).unwrap(), 0).unwrap();
    assert_eq!(rows.len() as u64, total);
    let flagged: HashMap<&str, u32> = rows
        .iter()
        .step_by(rows.len() / size.flags)
        .take(size.flags)
        .map(|r| (r.content_hash.as_str(), r.summary.body_count))
        .collect();
    for hash in flagged.keys() {
        index.set_flag(hash, true).unwrap();
    }
    let matching = flagged.values().map(|&n| u64::from(n)).sum();
    let only_flagged = Filter {
        flagged: Some(true),
        ..Filter::default()
    };
    let rows = filtered(timings, "flagged only", &only_flagged, matching);
    assert!(rows.iter().all(|r| r.flagged));
}

/// The facets whose name holds `part`; there are some, and not all.
fn named(facets: &[Facet], part: &str) -> Vec<Facet> {
    let found: Vec<Facet> = facets
        .iter()
        .filter(|f| f.label.to_lowercase().contains(part))
        .cloned()
        .collect();
    assert!(!found.is_empty() && found.len() < facets.len());
    found
}

fn date_of(row: &Row) -> String {
    row.summary.date.unwrap().to_string()
}

/// Changes, adds and deletes files, then checks what the next scan does.
fn check_incremental(
    root: &Path,
    index: &Index,
    db: &Path,
    expected: &Expected,
    size: &Size,
    peak: &mut u64,
) {
    // Changed and deleted files are spread over the folder and never the same.
    let step = size.files / size.changes;
    let mut invoices = expected.invoices;
    for i in 0..size.changes {
        load_gen::write_file(root, i * step, 1).unwrap();
        let deleted = i * step + step / 2;
        fs::remove_file(root.join(load_gen::relative_path(deleted))).unwrap();
        invoices -= load_gen::bodies(deleted);
        let added = size.files + i;
        load_gen::write_file(root, added, 0).unwrap();
        invoices += load_gen::bodies(added);
    }

    println!();
    let report = timed_scan("incremental scan", root, index, db, peak);
    let changes = size.changes as u64;
    assert_eq!(
        report,
        ScanReport {
            added: changes,
            updated: changes,
            removed: changes,
            unchanged: size.files as u64 - 2 * changes,
            ..ScanReport::default()
        }
    );
    assert_eq!(index.count(&Filter::default()).unwrap(), invoices);
}
