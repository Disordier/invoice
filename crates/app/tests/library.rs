mod common;

use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use invoice_app::backend::{Event, FacetKind, Filter, Row};
use serde_json::json;

use common::{
    App, FIXTURES, Lab, code, copy_fixture, copy_folder, index_path, load_gen, write_message,
};

#[test]
fn apre_e_scandisce() {
    let lab = Lab::with_fixtures();
    let app = lab.app();
    let state = app.backend.library_state();
    assert_eq!(json!(state), json!({ "scanning": false }));
    assert_eq!(
        code(app.backend.list_invoices(Filter::default(), 0, 50)),
        "nessuna_cartella"
    );
    assert_eq!(code(app.backend.start_scan()), "nessuna_cartella");
    app.backend.cancel_scan();

    app.open(&lab.root());
    let report = app.wait_finished();
    assert_eq!(
        json!(report),
        json!({ "added": 4, "updated": 0, "removed": 0, "unchanged": 0,
                "notInvoices": 1, "errors": 1, "interrupted": false })
    );
    assert!(!app.backend.library_state().scanning);

    let page = app.list(Filter::default());
    assert_eq!((page.total, page.rows.len()), (6, 6));
    let batch: Vec<&Row> = page
        .rows
        .iter()
        .filter(|row| row.file_name == "lotto.xml")
        .collect();
    assert_eq!(batch.len(), 3);
    assert!(batch.iter().all(|row| row.body_count == 3));
    assert!(batch.iter().all(|row| row.path == "2026/lotto.xml"));
    let ordinary = app.row("ordinaria.xml");
    assert_eq!(ordinary.doc_type_title.as_deref(), Some("Fattura"));
    assert!(!ordinary.signed && !ordinary.from_pec);
    let signed = app.row("ordinaria.xml.p7m");
    assert!(signed.signed && signed.from_pec);

    let page = app
        .backend
        .list_invoices(Filter::default(), 3, 5000)
        .unwrap();
    assert_eq!((page.total, page.rows.len()), (6, 3));

    let errors = app.backend.scan_errors().unwrap();
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].path, "rotto.xml");
    assert!(!errors[0].message.is_empty());
}

/// The keys are those of `Row` in `ui/src/lib/types.ts`.
#[test]
fn una_riga_ha_i_campi_del_contratto() {
    let lab = Lab::with_fixtures();
    let app = lab.app();
    app.open(&lab.root());
    app.wait_finished();

    let mut row = app.row("ordinaria.xml");
    row.causale = Some("c".into());
    row.supplier.vat_id = Some("IT1".into());
    row.supplier.tax_code = Some("CF".into());
    let json = json!(row);
    let keys = |value: &serde_json::Value| -> Vec<String> {
        let mut keys: Vec<_> = value.as_object().unwrap().keys().cloned().collect();
        keys.sort();
        keys
    };
    assert_eq!(
        keys(&json),
        [
            "attachments",
            "bodyCount",
            "causale",
            "customer",
            "date",
            "docType",
            "docTypeTitle",
            "fileName",
            "flagged",
            "fromPec",
            "id",
            "number",
            "path",
            "signed",
            "supplier",
            "timestamped"
        ]
    );
    assert_eq!(keys(&json["id"]), ["body", "hash"]);
    assert_eq!(keys(&json["supplier"]), ["name", "taxCode", "vatId"]);
    let date = json["date"].as_str().unwrap();
    assert!(date.len() == 10 && date.as_bytes()[4] == b'-', "{date}");

    // What is missing is left out: `undefined`, not `null`.
    row.date = None;
    row.causale = None;
    row.doc_type_title = None;
    row.supplier.vat_id = None;
    row.supplier.tax_code = None;
    let json = json!(row);
    for key in ["date", "causale", "docTypeTitle"] {
        assert!(json.get(key).is_none(), "{key}");
    }
    assert_eq!(keys(&json["supplier"]), ["name"]);

    let filter: Filter = serde_json::from_value(json!({
        "year": 2026, "month": 3, "supplierId": "s", "customerId": "c", "flagged": true,
        "text": "t"
    }))
    .unwrap();
    assert_eq!(filter.supplier_id.as_deref(), Some("s"));
    assert_eq!(filter.customer_id.as_deref(), Some("c"));
    let kinds: [FacetKind; 2] = serde_json::from_value(json!(["supplier", "customer"])).unwrap();
    let facets = app
        .backend
        .facets(kinds[0], Filter::default(), None)
        .unwrap();
    assert_eq!(keys(&json!(facets[0])), ["count", "id", "label"]);
}

#[test]
fn ricorda_la_cartella() {
    let lab = Lab::with_fixtures();
    let app = lab.app();
    app.open(&lab.root());
    app.wait_finished();
    app.close();

    let app = lab.gated();
    let state = app.backend.library_state();
    assert_eq!(state.folder.as_deref(), lab.root().to_str());
    assert_eq!(state.folder_problem, None);
    // The scan cannot go past its first file.
    app.wait_progress();
    assert_eq!(app.list(Filter::default()).total, 6);
    assert!(app.backend.library_state().scanning);

    let mut app = app;
    app.gate = None;
    assert_eq!(app.wait_finished().unchanged, 6);
}

#[test]
fn cartella_sparita() {
    let lab = Lab::with_fixtures();
    let app = lab.app();
    app.open(&lab.root());
    app.wait_finished();
    let hash = app.row("ordinaria.xml").id.hash;
    let away = lab.temp.path().join("altrove");

    // While the application is open, and then before it is.
    fs::rename(lab.root(), &away).unwrap();
    let missing = |app: &App| {
        let state = app.backend.library_state();
        assert_eq!(state.folder.as_deref(), lab.root().to_str());
        assert!(state.folder_problem.is_some_and(|p| !p.is_empty()));
        assert!(!state.scanning);
        let list = app.backend.list_invoices(Filter::default(), 0, 50);
        assert_eq!(code(list), "nessuna_cartella");
        assert_eq!(code(app.backend.set_flag(&hash, true)), "nessuna_cartella");
        assert_eq!(code(app.backend.start_scan()), "cartella");
    };
    missing(&app);
    app.close();
    let app = lab.app();
    missing(&app);

    // It is back: updating is enough, and the index has kept everything.
    fs::rename(&away, lab.root()).unwrap();
    app.backend.start_scan().unwrap();
    assert_eq!(app.wait_finished().unchanged, 6);
    assert_eq!(app.backend.library_state().folder_problem, None);
    assert_eq!(app.list(Filter::default()).total, 6);
}

#[test]
fn una_cartella_che_non_si_apre_lascia_la_precedente() {
    let lab = Lab::with_fixtures();
    let app = lab.app();
    app.open(&lab.root());
    app.wait_finished();
    for path in ["no", "fatture/ordinaria.xml"] {
        let path = lab.temp.path().join(path);
        let error = app.backend.open_folder(path.to_str().unwrap()).unwrap_err();
        assert_eq!(error.code, "cartella");
    }
    let state = app.backend.library_state();
    assert_eq!(state.folder.as_deref(), lab.root().to_str());
    assert_eq!(app.list(Filter::default()).total, 6);
}

/// Flags the invoice in `ordinaria.xml`.
fn flag_one(app: &App) {
    let hash = app.row("ordinaria.xml").id.hash;
    app.backend.set_flag(&hash, true).unwrap();
    assert_eq!(app.next(), Event::LibraryChanged);
}

#[test]
fn indice_di_un_altra_cartella() {
    let lab = Lab::with_fixtures();
    let app = lab.app();
    app.open(&lab.root());
    app.wait_finished();
    flag_one(&app);

    // A copy: the first folder is still there, and nothing is taken from it.
    let copy = lab.temp.path().join("copia");
    copy_folder(&lab.root(), &copy);
    app.open(&copy);
    assert_eq!(app.wait_finished().added, 4);
    assert_eq!(app.flagged(), 0);

    // Moved, with the application open: an index of its own, with the flags.
    app.open(&lab.root());
    app.wait_finished();
    let moved = lab.temp.path().join("spostata");
    fs::rename(lab.root(), &moved).unwrap();
    app.open(&moved);
    assert_eq!(app.wait_finished().added, 4);
    assert_eq!(app.flagged(), 1);
    app.close();

    // Moved while it was closed.
    let again = lab.temp.path().join("spostata ancora");
    fs::rename(&moved, &again).unwrap();
    let app = lab.app();
    assert!(app.backend.library_state().folder_problem.is_some());
    app.open(&again);
    assert_eq!(app.wait_finished().added, 4);
    assert_eq!(app.flagged(), 1);
}

/// As a USB drive does when its letter changes and changes back.
#[test]
fn una_cartella_che_torna_al_suo_posto_porta_i_contrassegni_nuovi() {
    let lab = Lab::with_fixtures();
    let app = lab.app();
    app.open(&lab.root());
    app.wait_finished();
    let moved = lab.temp.path().join("spostata");
    fs::rename(lab.root(), &moved).unwrap();
    app.open(&moved);
    app.wait_finished();
    flag_one(&app);

    fs::rename(&moved, lab.root()).unwrap();
    app.open(&lab.root());
    // The index that was already there.
    assert_eq!(app.wait_finished().unchanged, 6);
    assert_eq!(app.flagged(), 1);
}

#[test]
fn i_contrassegni_seguono_la_cartella_anche_con_la_vecchia_sessione_in_uso() {
    let lab = Lab::with_fixtures();
    let app = lab.app();
    app.open(&lab.root());
    app.wait_finished();
    flag_one(&app);
    let held = app.backend.session().unwrap();
    let moved = lab.temp.path().join("spostata");
    fs::rename(lab.root(), &moved).unwrap();
    app.open(&moved);
    app.wait_finished();
    assert_eq!(app.flagged(), 1);
    drop(held);
}

/// Windows neither moves nor deletes a file that is open: who has seen the
/// backend go can do it with the index. Its timer may still be ending.
#[test]
fn chiusa_l_app_l_indice_non_e_piu_in_uso() {
    let lab = Lab::with_fixtures();
    for _ in 0..20 {
        let app = lab.app();
        app.open(&lab.root());
        app.wait_finished();
        let session = Arc::downgrade(&app.backend.session().unwrap());
        drop(app.backend);
        assert!(session.upgrade().is_none());
    }
}

#[test]
fn contrassegni_non_importati_si_riprovano() {
    let lab = Lab::with_fixtures();
    let data = lab.temp.path().join("dati");
    let app = lab.app();
    app.open(&lab.root());
    app.wait_finished();
    flag_one(&app);
    app.close();

    let index = index_path(&data, &lab.root()).unwrap();
    let aside = data.join("da parte");
    fs::rename(&index, &aside).unwrap();
    fs::write(&index, "not a database").unwrap();
    let moved = lab.temp.path().join("spostata");
    fs::rename(lab.root(), &moved).unwrap();
    let app = lab.app();
    app.open(&moved);
    assert_eq!(app.wait_finished().added, 4);
    assert_eq!(app.flagged(), 0);
    let log = fs::read_to_string(data.join("invoice.log")).unwrap();
    assert_eq!(log.lines().count(), 1, "{log}");
    assert!(log.ends_with(" flags import: error\n"), "{log}");

    // Another folder meanwhile, and another run.
    let other = lab.temp.path().join("altra");
    copy_fixture("semplificata.xml", &other.join("a.xml"));
    app.open(&other);
    app.wait_finished();
    app.close();
    fs::rename(&aside, &index).unwrap();
    let app = lab.app();
    app.open(&moved);
    app.wait_finished();
    assert_eq!(app.flagged(), 1);

    // Done once: a flag removed since then does not come back.
    let hash = app.row("ordinaria.xml").id.hash;
    app.backend.set_flag(&hash, false).unwrap();
    app.open(&moved);
    app.wait_finished();
    assert_eq!(app.flagged(), 0);
}

/// An unplugged drive looks like a folder that was moved.
#[test]
fn una_cartella_assente_conserva_il_suo_indice() {
    let lab = Lab::with_fixtures();
    let app = lab.app();
    app.open(&lab.root());
    app.wait_finished();
    flag_one(&app);
    let away = lab.temp.path().join("staccata");
    fs::rename(lab.root(), &away).unwrap();

    let other = lab.temp.path().join("altra");
    copy_fixture("semplificata.xml", &other.join("diversa.xml"));
    app.open(&other);
    app.wait_finished();
    assert_eq!(app.list(Filter::default()).total, 1);
    assert_eq!(app.flagged(), 0);

    fs::rename(&away, lab.root()).unwrap();
    app.open(&lab.root());
    assert_eq!(app.wait_finished().unchanged, 6);
    assert_eq!(app.flagged(), 1);
}

/// The first thing asked for is a folder that cannot be opened.
#[test]
fn un_apertura_fallita_non_dimentica_la_cartella() {
    let lab = Lab::with_fixtures();
    let app = lab.app();
    app.open(&lab.root());
    app.wait_finished();
    app.close();
    let app = lab.app();
    assert_eq!(code(app.backend.open_folder("/no/such")), "cartella");
    let state = app.backend.library_state();
    assert_eq!(state.folder.as_deref(), lab.root().to_str());
    assert_eq!(app.list(Filter::default()).total, 6);
}

#[test]
fn annulla() {
    let lab = Lab::with_many(3000);
    let mut app = lab.gated();
    app.open(&lab.root());
    app.wait_progress();
    let start = Instant::now();
    app.backend.cancel_scan();
    app.gate = None;
    let report = app.wait_finished();
    assert!(start.elapsed() < Duration::from_secs(10));
    assert!(report.interrupted);
    assert!(report.added < 3000);
    assert!(!app.backend.library_state().scanning);

    app.backend.start_scan().unwrap();
    let rest = app.wait_finished();
    assert!(!rest.interrupted);
    assert_eq!(rest.added + rest.unchanged, 3000);
    let expected: u64 = (0..3000).map(load_gen::bodies).sum();
    let page = app
        .backend
        .list_invoices(Filter::default(), 0, 5000)
        .unwrap();
    assert_eq!((page.total, page.rows.len()), (expected, 500));
}

#[test]
fn una_scansione_alla_volta() {
    let lab = Lab::with_fixtures();
    let app = lab.gated();
    app.open(&lab.root());
    app.wait_progress();
    app.backend.start_scan().unwrap();
    app.backend.start_scan().unwrap();
    let events = app.close();
    let finished = events
        .iter()
        .filter(|event| matches!(event, Event::ScanFinished(_)));
    assert_eq!(finished.count(), 1);
}

/// Asking for a scan while the cancelled one is still stopping is not lost.
#[test]
fn si_riavvia_subito_dopo_l_annullamento() {
    let lab = Lab::with_many(500);
    let app = lab.app();
    app.open(&lab.root());
    app.wait_progress();
    app.backend.cancel_scan();
    app.backend.start_scan().unwrap();
    assert!(app.wait_finished().interrupted);
    let report = app.wait_finished();
    assert!(!report.interrupted);
    assert_eq!(report.added + report.unchanged, 500);
}

#[test]
fn cambiare_cartella_ferma_la_scansione() {
    let lab = Lab::with_many(2000);
    let other = lab.temp.path().join("altra");
    copy_fixture("ordinaria.xml", &other.join("ordinaria.xml"));
    let app = lab.app();
    app.open(&lab.root());
    app.wait_progress();
    let start = Instant::now();
    app.open(&other);
    // Only against a hang: that it did not wait is told by what was not read.
    assert!(start.elapsed() < Duration::from_secs(10));
    // The first scan has said all it had to before the second starts.
    let first = app.wait_finished();
    assert!(first.interrupted);
    assert!(first.added < 2000, "{}", first.added);
    let report = app.wait_finished();
    assert_eq!((report.added, report.interrupted), (1, false));
    assert_eq!(app.list(Filter::default()).total, 1);
}

/// Dropping the backend stops the scan: `close` would hear it go on.
#[test]
fn la_scansione_finisce_con_il_backend() {
    let lab = Lab::with_many(2000);
    let app = lab.app();
    app.open(&lab.root());
    app.wait_progress();
    let events = app.close();
    assert_eq!(events.last(), Some(&Event::LibraryChanged));
    assert!(
        events
            .iter()
            .any(|event| matches!(event, Event::ScanFinished(report) if report.interrupted))
    );
}

#[test]
fn filtri_e_faccette() {
    let lab = Lab::with_many(300);
    let app = lab.app();
    app.open(&lab.root());
    app.wait_finished();
    for row in app.list(Filter::default()).rows.iter().step_by(3) {
        app.backend.set_flag(&row.id.hash, true).unwrap();
    }
    let index = lab.index(&lab.root());
    let sample = app.list(Filter::default()).rows.swap_remove(0);
    let date = sample.date.unwrap();
    let year: i32 = date[..4].parse().unwrap();
    let month: u32 = date[5..7].parse().unwrap();

    let years = app.backend.years(Filter::default()).unwrap();
    assert_eq!(years, index.years().unwrap());
    assert!(years.contains(&year));
    let of_year = || Filter {
        year: Some(year),
        ..Filter::default()
    };
    let months = app.backend.months(of_year()).unwrap();
    let counted: Vec<(u32, u64)> = months.iter().map(|m| (m.month, m.count)).collect();
    assert_eq!(counted, index.month_counts(&of_year().into()).unwrap());
    assert!(months.iter().any(|m| m.month == month && m.count > 0));

    // Every combination of the six filters, all of which the sample satisfies.
    let mut selective = 0;
    for bits in 0..64 {
        let on = |bit: u32| bits & (1 << bit) != 0;
        let filter = Filter {
            year: on(0).then_some(year),
            month: on(1).then_some(month),
            supplier_id: on(2).then(|| sample.supplier.vat_id.clone().unwrap()),
            customer_id: on(3).then(|| sample.customer.vat_id.clone().unwrap()),
            flagged: on(4).then_some(true),
            text: on(5).then(|| sample.causale.clone().unwrap()),
        };
        let expected = invoice_core::Filter {
            year: filter.year,
            month: filter.month,
            supplier_id: filter.supplier_id.clone(),
            customer_id: filter.customer_id.clone(),
            flagged: filter.flagged,
            text: filter.text.clone(),
        };
        let total = app.list(filter.clone()).total;
        assert_eq!(total, index.count(&expected).unwrap(), "{bits:06b}");
        assert!(total > 0, "{bits:06b}");
        selective += usize::from(total < 330);

        for (kind, facets) in [
            (FacetKind::Supplier, index.suppliers(&expected, None)),
            (FacetKind::Customer, index.customers(&expected, None)),
        ] {
            let found = app.backend.facets(kind, filter.clone(), None).unwrap();
            let found: Vec<_> = found
                .into_iter()
                .map(|f| (f.id, f.label, f.count))
                .collect();
            let facets = facets.unwrap().into_iter();
            assert_eq!(
                found,
                facets.map(|f| (f.id, f.label, f.count)).collect::<Vec<_>>()
            );
        }
    }
    assert_eq!(selective, 63);

    let name = Some(sample.supplier.name.as_str());
    let found = app
        .backend
        .facets(FacetKind::Supplier, Filter::default(), name)
        .unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(Some(&found[0].id), sample.supplier.vat_id.as_ref());
}

#[test]
fn contrassegna_durante_la_scansione() {
    let lab = Lab::with_many(2000);
    let app = lab.app();
    app.open(&lab.root());
    app.wait_progress();
    let mut during = 0;
    let first = fs::read(lab.root().join(load_gen::relative_path(0))).unwrap();
    let hash = invoice_core::content_hash(&first);
    loop {
        let start = Instant::now();
        app.backend.set_flag(&hash, true).unwrap();
        // Only against a hang: a flag that waited for the whole scan leaves
        // none made during it, as asserted below.
        assert!(start.elapsed() < Duration::from_secs(10));
        if !app.backend.library_state().scanning {
            break;
        }
        during += 1;
    }
    assert!(during > 0);
    let filter = Filter {
        flagged: Some(true),
        ..Filter::default()
    };
    let rows = app.list(filter).rows;
    assert_eq!(rows.len() as u64, load_gen::bodies(0));
    assert_eq!(rows[0].id.hash, hash);
    let events = app.close();
    // One for each flag, and one of the scan.
    let changed = events.iter().filter(|e| **e == Event::LibraryChanged);
    assert_eq!(changed.count(), during + 2);
    let finished = events.iter().find_map(|event| match event {
        Event::ScanFinished(report) => Some(report),
        _ => None,
    });
    assert_eq!(finished.unwrap().added, 2000);
}

#[test]
fn avanzamento_non_inonda() {
    let lab = Lab::with_many(2000);
    let app = lab.app();
    let start = Instant::now();
    app.open(&lab.root());
    let mut progress = Vec::new();
    loop {
        match app.next() {
            Event::ScanProgress { done, total } => progress.push((done, total)),
            Event::ScanFinished(_) => break,
            Event::LibraryChanged | Event::PecProgress(_) | Event::PecFinished(_) => {}
        }
    }
    let tenths = start.elapsed().as_millis() as usize / 100;
    assert!(!progress.is_empty());
    assert!(
        progress.len() <= tenths + 1,
        "{} in {tenths}",
        progress.len()
    );
    assert!(progress.iter().all(|(_, total)| *total == 2000));
    assert!(progress.is_sorted_by(|a, b| a.0 < b.0));
}

#[test]
fn la_prima_copia_che_esiste_ancora() {
    let lab = Lab::empty();
    for name in ["a.xml", "b.xml"] {
        copy_fixture("ordinaria.xml", &lab.root().join(name));
    }
    let app = lab.app();
    app.open(&lab.root());
    app.wait_finished();
    let hash = app.row("a.xml").id.hash;
    let session = app.backend.session().unwrap();
    let content = fs::read(Path::new(FIXTURES).join("ordinaria.xml")).unwrap();

    let source = session.source(&hash).unwrap();
    let real = fs::canonicalize(lab.root()).unwrap();
    assert_eq!(source.path, real.join("a.xml"));
    assert_eq!(source.file_name, "a.xml");
    assert_eq!(source.bytes, content);

    fs::remove_file(lab.root().join("a.xml")).unwrap();
    let source = session.source(&hash).unwrap();
    assert_eq!(source.file_name, "b.xml");
    assert_eq!(source.bytes, content);

    fs::remove_file(lab.root().join("b.xml")).unwrap();
    assert_eq!(session.source(&hash).unwrap_err().code, "file_assente");
    let unknown = session.source(&"0".repeat(64)).unwrap_err();
    assert_eq!(unknown.code, "file_assente");
}

#[test]
fn preferisce_il_file_sciolto() {
    let lab = Lab::empty();
    write_message(&lab.root().join("a.eml"), &[("ordinaria.xml", "uno.xml")]);
    copy_fixture("ordinaria.xml", &lab.root().join("z/sciolta.xml"));
    let app = lab.app();
    app.open(&lab.root());
    app.wait_finished();
    let row = app.row("sciolta.xml");
    assert_eq!(
        (row.path.as_str(), &row.inside_email),
        ("z/sciolta.xml", &None)
    );
    let session = app.backend.session().unwrap();
    let real = fs::canonicalize(lab.root()).unwrap();
    let source = session.source(&row.id.hash).unwrap();
    assert_eq!(source.path, real.join("z/sciolta.xml"));
    assert_eq!(source.inside_email, None);
    let both = [real.join("z/sciolta.xml"), real.join("a.eml")];
    assert_eq!(session.copies(&row.id.hash).unwrap(), both);

    // Without it, the one in the message is as good.
    fs::remove_file(lab.root().join("z/sciolta.xml")).unwrap();
    let source = session.source(&row.id.hash).unwrap();
    assert_eq!(source.path, real.join("a.eml"));
    assert_eq!(source.file_name, "uno.xml");
    assert_eq!(source.inside_email.as_deref(), Some("a.eml"));
    let content = fs::read(Path::new(FIXTURES).join("ordinaria.xml")).unwrap();
    assert_eq!(source.bytes, content);
}

#[test]
fn la_riga_dice_in_quale_messaggio_e_il_file() {
    let lab = Lab::empty();
    write_message(
        &lab.root().join("posta/a.eml"),
        &[("ordinaria.xml", "uno.xml")],
    );
    copy_fixture("lotto.xml", &lab.root().join("lotto.xml"));
    let app = lab.app();
    app.open(&lab.root());
    app.wait_finished();
    let row = json!(app.row("uno.xml"));
    assert_eq!(row["path"], "posta/a.eml");
    assert_eq!(row["insideEmail"], "a.eml");
    assert!(json!(app.row("lotto.xml")).get("insideEmail").is_none());
}

/// What was listed is not there any more, even if a file has its name.
#[test]
fn un_file_cambiato_dopo_la_scansione_non_e_quella_fattura() {
    let lab = Lab::empty();
    for name in ["a.xml", "b.xml"] {
        copy_fixture("ordinaria.xml", &lab.root().join(name));
    }
    let app = lab.app();
    app.open(&lab.root());
    app.wait_finished();
    let hash = app.row("a.xml").id.hash;
    let session = app.backend.session().unwrap();
    let real = fs::canonicalize(lab.root()).unwrap();
    let both = [real.join("a.xml"), real.join("b.xml")];
    assert_eq!(session.copies(&hash).unwrap(), both);

    copy_fixture("semplificata.xml", &lab.root().join("a.xml"));
    assert_eq!(session.source(&hash).unwrap().file_name, "b.xml");
    assert_eq!(session.copies(&hash).unwrap(), both[1..]);

    copy_fixture("semplificata.xml", &lab.root().join("b.xml"));
    assert_eq!(session.source(&hash).unwrap_err().code, "file_assente");
    assert!(session.copies(&hash).unwrap().is_empty());
}

#[cfg(unix)]
#[test]
fn un_collegamento_che_esce_dalla_cartella_non_si_legge() {
    use std::os::unix::fs::symlink;

    let lab = Lab::empty();
    copy_fixture("ordinaria.xml", &lab.root().join("sub/a.xml"));
    let app = lab.app();
    app.open(&lab.root());
    app.wait_finished();
    let hash = app.row("a.xml").id.hash;
    let session = app.backend.session().unwrap();
    assert!(session.source(&hash).is_ok());

    // The file, and then its folder, replaced by a link to the same content.
    let outside = lab.temp.path().join("fuori");
    fs::rename(lab.root().join("sub"), &outside).unwrap();
    fs::create_dir(lab.root().join("sub")).unwrap();
    symlink(outside.join("a.xml"), lab.root().join("sub/a.xml")).unwrap();
    assert_eq!(session.source(&hash).unwrap_err().code, "file_assente");
    fs::remove_dir_all(lab.root().join("sub")).unwrap();
    symlink(&outside, lab.root().join("sub")).unwrap();
    assert_eq!(session.source(&hash).unwrap_err().code, "file_assente");
}

/// A file in error is not read again until it changes: it is still not imported.
#[test]
fn i_file_non_importati_si_contano_anche_dopo_la_prima_scansione() {
    let lab = Lab::with_fixtures();
    let app = lab.app();
    app.open(&lab.root());
    assert_eq!(app.wait_finished().errors, 1);
    app.backend.start_scan().unwrap();
    let report = app.wait_finished();
    assert_eq!((report.unchanged, report.errors), (6, 1));
    let errors = app.backend.scan_errors().unwrap();
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].path, "rotto.xml");
    app.close();

    // And at the next start.
    let app = lab.app();
    app.backend.library_state();
    assert_eq!(app.wait_finished().errors, 1);

    // Until it is gone.
    fs::remove_file(lab.root().join("rotto.xml")).unwrap();
    app.backend.start_scan().unwrap();
    assert_eq!(app.wait_finished().errors, 0);
    assert!(app.backend.scan_errors().unwrap().is_empty());
}

/// What cannot be listed is not in the index: it is listed for the scan that
/// found it. Linux only: elsewhere such a name cannot be made.
#[cfg(target_os = "linux")]
#[test]
fn si_elencano_anche_le_cartelle_illeggibili_e_i_nomi_non_validi() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::PermissionsExt;

    let lab = Lab::with_fixtures();
    // Two names that look the same once shown.
    for name in [&b"a\xff.xml"[..], b"a\xfe.xml"] {
        fs::write(lab.root().join(OsStr::from_bytes(name)), "").unwrap();
    }
    let closed = lab.root().join("chiusa");
    fs::create_dir(&closed).unwrap();
    let mode = |mode| fs::set_permissions(&closed, fs::Permissions::from_mode(mode)).unwrap();
    mode(0o000);
    // Permissions do not stop the superuser.
    let listed = fs::read_dir(&closed).is_ok();
    let expected = if listed { 3 } else { 4 };

    let app = lab.app();
    app.open(&lab.root());
    assert_eq!(app.wait_finished().errors, expected);
    app.backend.start_scan().unwrap();
    assert_eq!(app.wait_finished().errors, expected);
    let errors = app.backend.scan_errors().unwrap();
    mode(0o755);
    let paths: Vec<&str> = errors.iter().map(|error| error.path.as_str()).collect();
    assert_eq!(paths.len() as u64, expected);
    assert!(paths.contains(&"rotto.xml"));
    assert!(paths.contains(&"a\u{fffd}.xml"));
    assert_eq!(listed, !paths.contains(&"chiusa"));
    assert!(paths.is_sorted());

    // Gone with the next scan that does not find them.
    app.backend.start_scan().unwrap();
    assert_eq!(app.wait_finished().errors, 3);
}

/// Not being able to tell whether an index is there is not the same as its
/// being gone. Unix only: Windows calls this path not found.
#[cfg(unix)]
#[test]
fn un_indice_che_non_si_puo_esaminare_non_si_dimentica() {
    let lab = Lab::with_fixtures();
    let app = lab.app();
    app.open(&lab.root());
    app.wait_finished();
    app.close();

    // A path through a file: looking at it fails, though not as "not found".
    let data = lab.temp.path().join("dati");
    let file = data.join("un file");
    fs::write(&file, "").unwrap();
    let source = file.join("index.sqlite").to_str().unwrap().to_owned();
    let index = index_path(&data, &lab.root()).unwrap();
    let due = format!("index:{}", index.to_str().unwrap());
    lab.store().set(&due, &source).unwrap();

    let app = lab.app();
    app.open(&lab.root());
    app.wait_finished();
    app.close();
    assert_eq!(lab.store().get(&due).unwrap(), Some(source));
}

/// What is remembered of the folder is written all together or not at all.
#[test]
fn se_non_si_puo_ricordare_la_cartella_le_impostazioni_non_cambiano() {
    let lab = Lab::with_fixtures();
    let app = lab.app();
    app.open(&lab.root());
    app.wait_finished();
    let before = lab.store().all().unwrap();
    let database = rusqlite::Connection::open(lab.temp.path().join("dati/app.sqlite")).unwrap();
    database
        .execute_batch(
            "CREATE TRIGGER rotto BEFORE INSERT ON settings WHEN new.key = 'folder'
             BEGIN SELECT RAISE(ABORT, 'no'); END",
        )
        .unwrap();

    let other = lab.temp.path().join("altra");
    copy_fixture("semplificata.xml", &other.join("a.xml"));
    let error = app
        .backend
        .open_folder(other.to_str().unwrap())
        .unwrap_err();
    assert_eq!(error.code, "impostazioni");
    assert_eq!(lab.store().all().unwrap(), before);
    let state = app.backend.library_state();
    assert_eq!(state.folder.as_deref(), lab.root().to_str());
    assert_eq!(app.list(Filter::default()).total, 6);
}
