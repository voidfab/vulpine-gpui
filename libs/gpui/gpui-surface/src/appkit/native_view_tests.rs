//! The pure half of the native views (no window): the allowlist, the spec's file rule, the frame rule.

use super::*;

#[test]
fn an_action_off_the_kinds_allowlist_is_refused() {
    assert_eq!(
        check(Kind::QuickLook, "pdf.next"),
        Err(Refusal::NotAllowed {
            kind: Kind::QuickLook,
            action: Action::PdfNext
        })
    );
    assert!(check(Kind::Pdf, "media.play").is_err());
    assert!(check(Kind::Media, "pdf.goToPage").is_err());
    assert_eq!(check(Kind::Pdf, "pdf.next"), Ok(Action::PdfNext));
    assert_eq!(check(Kind::Media, "media.pause"), Ok(Action::MediaPause));
}

#[test]
fn a_word_no_action_has_is_refused_never_guessed() {
    for word in [
        "exec",
        "eval",
        "shell",
        "open",
        "readFile",
        "pdf.NEXT",
        " focus",
        "browser.navigate",
        "",
    ] {
        assert_eq!(
            check(Kind::Pdf, word),
            Err(Refusal::UnknownAction(word.to_string())),
            "{word:?}"
        );
    }
}

/// A naming check only: no action's name speaks of a shell, script text, a file or a URL. What an action does is held
/// by the host's one match (host.rs, `NativeView::run`), which has no arm that reads, runs or evaluates.
#[test]
fn action_names_never_name_a_shell_script_file_or_url() {
    for kind in Kind::ALL {
        for action in kind.actions() {
            let name = action.name();
            for word in [
                "exec", "eval", "script", "shell", "file", "path", "open", "navigate", "url",
            ] {
                assert!(
                    !name.to_ascii_lowercase().contains(word),
                    "{name} on {kind:?}"
                );
            }
        }
    }
}

#[test]
fn every_kind_shares_the_common_actions_and_names_round_trip() {
    for kind in Kind::ALL {
        for common in [
            Action::Focus,
            Action::Blur,
            Action::SetVisible,
            Action::State,
            Action::Dispose,
        ] {
            assert!(kind.allows(common), "{kind:?} {common:?}");
        }
        assert_eq!(Kind::parse(kind.name()), Some(kind));
    }
    for action in Action::ALL {
        assert_eq!(Action::parse(action.name()), Some(action));
    }
    assert_eq!(
        Kind::parse("web"),
        None,
        "a web page is the webpanel's, not a kind here"
    );
}

#[test]
fn a_spec_names_one_absolute_existing_file() {
    let dir = scratch("spec");
    let file = dir.join("three pages #1 'q'.pdf");
    std::fs::write(&file, b"%PDF-1.4").unwrap();
    let spec = Spec::new(Kind::Pdf, &file).unwrap();
    assert_eq!(spec.file, std::fs::canonicalize(&file).unwrap());
    assert_eq!(spec.trust, Trust::Static);
    assert_eq!(spec.redacted(), "three pages #1 'q'.pdf");
    // through a symlink and a `..`, the same real file
    let traversal = dir.join("sub").join("..").join("three pages #1 'q'.pdf");
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    assert_eq!(Spec::new(Kind::Pdf, &traversal).unwrap().file, spec.file);
    assert!(matches!(
        Spec::new(Kind::Pdf, "relative.pdf"),
        Err(Refusal::Path(_))
    ));
    assert!(
        matches!(Spec::new(Kind::Pdf, &dir), Err(Refusal::Path(_))),
        "a folder is no file"
    );
    assert!(matches!(
        Spec::new(Kind::Media, dir.join("missing.mp4")),
        Err(Refusal::Path(_))
    ));
    assert_eq!(
        Spec::with_trust(Kind::QuickLook, &file, Trust::Interactive),
        Err(Refusal::Trust(Kind::QuickLook))
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_frame_is_the_bounds_cut_to_the_mask_and_hidden_when_suppressed() {
    let bounds = [10.0, 20.0, 100.0, 50.0];
    assert_eq!(
        visible_rect(bounds, [0.0, 0.0, 800.0, 600.0], false),
        Some(bounds)
    );
    assert_eq!(
        visible_rect(bounds, [0.0, 0.0, 60.0, 40.0], false),
        Some([10.0, 20.0, 50.0, 20.0])
    );
    assert_eq!(
        visible_rect(bounds, [500.0, 0.0, 10.0, 10.0], false),
        None,
        "scrolled away"
    );
    assert_eq!(
        visible_rect(bounds, [0.0, 0.0, 800.0, 600.0], true),
        None,
        "an overlay is up"
    );
    assert_eq!(
        visible_rect([0.0, 0.0, 0.5, 40.0], [0.0, 0.0, 800.0, 600.0], false),
        None
    );
}

#[test]
fn refusals_read_as_words() {
    let not = Refusal::NotAllowed {
        kind: Kind::QuickLook,
        action: Action::MediaPlay,
    };
    assert_eq!(
        not.to_string(),
        "`media.play` is not an action of quicklook views"
    );
    assert_eq!(
        Refusal::UnknownAction("exec".into()).to_string(),
        "`exec` is not a native-view action"
    );
}

#[test]
fn capabilities_name_the_interface_and_only_allowlisted_actions() {
    let caps = capabilities();
    assert_eq!(caps.interface, INTERFACE);
    for (kind, actions) in &caps.kinds {
        assert_eq!(*actions, kind.actions());
    }
}

/// A scratch folder in the temp dir, removed by the test.
fn scratch(name: &str) -> std::path::PathBuf {
    let base = std::env::temp_dir();
    let dir = base.join(format!("native-view-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn a_real_symlink_resolves_to_its_file_and_one_to_a_folder_is_refused() {
    let dir = scratch("links");
    let file = dir.join("real.pdf");
    std::fs::write(&file, b"%PDF-1.4").unwrap();
    let link = dir.join("link.pdf");
    std::os::unix::fs::symlink(&file, &link).unwrap();
    let spec = Spec::new(Kind::Pdf, &link).unwrap();
    assert_eq!(spec.file, std::fs::canonicalize(&file).unwrap());
    assert_eq!(
        spec.redacted(),
        "real.pdf",
        "the spec names the real file, not the link"
    );
    let to_folder = dir.join("folder-link");
    std::os::unix::fs::symlink(&dir, &to_folder).unwrap();
    assert!(matches!(
        Spec::new(Kind::Pdf, &to_folder),
        Err(Refusal::Path(_))
    ));
    let dangling = dir.join("dangling.pdf");
    std::os::unix::fs::symlink(dir.join("gone.pdf"), &dangling).unwrap();
    assert!(matches!(
        Spec::new(Kind::Pdf, &dangling),
        Err(Refusal::Path(_))
    ));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_fifo_or_a_folder_is_no_file() {
    let dir = scratch("fifo");
    let fifo = dir.join("pipe.pdf");
    let made = std::process::Command::new("/usr/bin/mkfifo")
        .arg(&fifo)
        .status()
        .unwrap();
    assert!(made.success());
    assert!(
        matches!(Spec::new(Kind::Media, &fifo), Err(Refusal::Path(_))),
        "a FIFO would block the view's read"
    );
    assert!(matches!(
        Spec::new(Kind::QuickLook, &dir),
        Err(Refusal::Path(_))
    ));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn within_refuses_a_file_outside_the_hosts_folders_even_through_a_link() {
    let dir = scratch("within");
    let cache = dir.join("cache");
    let elsewhere = dir.join("elsewhere");
    std::fs::create_dir_all(&cache).unwrap();
    std::fs::create_dir_all(&elsewhere).unwrap();
    let inside = cache.join("a.pdf");
    let outside = elsewhere.join("b.pdf");
    std::fs::write(&inside, b"%PDF-1.4").unwrap();
    std::fs::write(&outside, b"%PDF-1.4").unwrap();
    assert!(Spec::new(Kind::Pdf, &inside)
        .unwrap()
        .within(&[&cache])
        .is_ok());
    assert!(matches!(
        Spec::new(Kind::Pdf, &outside).unwrap().within(&[&cache]),
        Err(Refusal::Path(_))
    ));
    // a link inside the cache that points out of it is judged by where it points
    let sneaky = cache.join("sneaky.pdf");
    std::os::unix::fs::symlink(&outside, &sneaky).unwrap();
    assert!(Spec::new(Kind::Pdf, &sneaky)
        .unwrap()
        .within(&[&cache])
        .is_err());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_pdf_link_guard_answers_both_delegate_calls_and_opens_nothing() {
    use objc2::msg_send;
    use objc2::runtime::{AnyObject, Bool};
    let guard = super::guard::LinkGuard::new();
    for selector in [
        objc2::sel!(PDFViewWillClickOnLink:withURL:),
        objc2::sel!(PDFViewOpenPDF:forRemoteGoToAction:),
    ] {
        // PDFKit asks this before it opens anything itself
        let answers: Bool = unsafe { msg_send![&*guard, respondsToSelector: selector] };
        assert!(answers.as_bool(), "{selector:?}");
    }
    let none = std::ptr::null_mut::<AnyObject>();
    let _: () = unsafe { msg_send![&*guard, PDFViewWillClickOnLink: none, withURL: none] };
    let _: () = unsafe { msg_send![&*guard, PDFViewOpenPDF: none, forRemoteGoToAction: none] };
    assert_eq!(guard.refused(), 2);
}
