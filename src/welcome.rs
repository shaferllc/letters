//! Setup: an address, then where to get its password, then signing in.

use rune::{Align, El, ScrollSpec, TextEdit, Tx, col, el, icon, row, text, text_input};

use crate::app::{App, Status};
use crate::provider::{Kind, domain};
use crate::setup::Step;
use crate::theme::{Theme, font, icons, leaded};
use crate::ui::BAR_H;

const WIDE: f32 = 420.0;

const GOOGLE_PASSWORDS: &str = "https://myaccount.google.com/apppasswords";
const GOOGLE_TWO_STEP: &str = "https://myaccount.google.com/signinoptions/twosv";
const GOOGLE_PROJECT: &str = "https://console.cloud.google.com/projectcreate";
const GOOGLE_NAME: &str = "https://console.cloud.google.com/auth/overview/create";
const GOOGLE_AUDIENCE: &str = "https://console.cloud.google.com/auth/audience";
const GOOGLE_CLIENT: &str = "https://console.cloud.google.com/auth/clients/create";
const APPLE_ACCOUNT: &str = "https://account.apple.com/account/manage";
const APPLE_MAIL: &str = "https://www.icloud.com/mail/";
const PROTON_BRIDGE: &str = "https://proton.me/mail/bridge";

pub fn welcome(app: &App, t: &Theme) -> El {
    let s = &app.setup;
    let form = match &s.step {
        Step::Address => address(app, t),
        Step::Who { elsewhere } => who(app, t, *elsewhere),
        Step::Password(Kind::Google) if s.browser => browser(app, t),
        Step::Password(kind) => password(app, t, *kind),
    };
    let wide = app.space.get().0;
    let side = (wide >= 860.0).then(|| crate::hero::greeting(app, t, (wide * 0.44).clamp(380.0, 620.0)));
    row().grow(1.0).h_full().children(side).child(col()
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .child(el().w_full().h(BAR_H).window_drag())
        .child(
            // Springs above and below keep it in the middle, and give way when the window is short.
            col()
                .key("setup")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec { stick_bottom: false })
                .items_center()
                .child(el().grow(1.0))
                .child(col().w(WIDE).child(form))
                .child(el().h(BAR_H))
                .child(el().grow(1.0)),
        ))
}

fn title(t: &Theme, what: &str) -> El {
    row()
        .w_full()
        .gap(10.0)
        .items_center()
        .child(el().size(38.0, 38.0).radius(11.0).center().fill(t.accent).child(icon(&icons::LETTER, 24.0).color(t.on_accent)))
        .child(text(what.to_string()).key("title").role("heading").font(font(23.0, 750.0)).color(t.text).truncate())
}

fn para(t: &Theme, what: &str) -> El {
    text(what.to_string()).font(leaded(13.0, 400.0, 19.0)).color(t.soft).wrap().w_full()
}

fn label(t: &Theme, what: &str) -> El {
    text(what.to_string()).font(font(12.0, 600.0)).color(t.soft)
}

fn trouble(app: &App, t: &Theme) -> Option<El> {
    app.setup.trouble.as_ref().map(|e| {
        text(e.clone()).key("trouble").role("alert").font(leaded(12.5, 500.0, 18.0)).color(t.danger).wrap().w_full()
    })
}

fn input(
    t: &Theme,
    key: &'static str,
    name: &str,
    hint: &str,
    value: &TextEdit,
    edit: fn(&mut App) -> &mut TextEdit,
    submit: fn(&mut App, &mut Tx),
) -> El {
    row().w_full().h(44.0).px(14.0).items_center().radius(11.0).fill(t.field).border(1.0, t.edge).child(
        text_input(value, font(15.0, 400.0))
            .key(key)
            .label(name.to_string())
            .test_id(crate::shy::PICTURE).placeholder(hint.to_string(), t.faint)
            .on_edit(edit)
            .single_line()
            .color(t.text)
            .caret(t.accent, t.accent.alpha(0.25))
            .align_y(Align::Center)
            .no_focus_ring()
            .grow(1.0)
            .h_full()
            .on_submit(submit),
    )
}

/// The one thing to do next.
fn main_button(t: &Theme, key: &'static str, name: &str, busy: bool, go: fn(&mut App, &mut Tx)) -> El {
    el().key(key)
        .role("button")
        .label(name.to_string())
        .focusable(true)
        .w_full()
        .h(44.0)
        .center()
        .radius(11.0)
        .press_scale(0.985)
        .fill(if busy { t.accent.alpha(0.6) } else { t.accent })
        .child(text(name.to_string()).font(font(15.0, 650.0)).color(t.on_accent))
        .on_press(go)
}

fn button(t: &Theme, key: String, name: &str) -> El {
    el().key(key)
        .role("button")
        .label(name.to_string())
        .focusable(true)
        .h(32.0)
        .px(14.0)
        .center()
        .radius(8.0)
        .fill(t.field)
        .hover(t.hover)
        .press(t.press)
        .child(text(name.to_string()).font(font(13.0, 600.0)).color(t.text))
}

fn link(t: &Theme, key: &'static str, name: &str, go: fn(&mut App, &mut Tx)) -> El {
    text(name.to_string())
        .key(key)
        .role("link")
        .focusable(true)
        .font(font(13.0, 500.0))
        .color(t.accent)
        .align_y(Align::Center)
        .h(24.0)
        .on_press(go)
}

fn address(app: &App, t: &Theme) -> El {
    let s = &app.setup;
    let first = app.accounts.is_empty();
    let mut form = col()
        .w_full()
        .gap(8.0)
        .child(title(t, if first { "Welcome to Letters" } else { "Add an account" }))
        .child(
            para(t, "Letters works with Gmail, iCloud, Proton, Fastmail, Yahoo and nearly any other mail service, including your own domain or a work address.")
                .mb(10.0),
        )
        .child(label(t, "Email address"))
        .child(input(t, "email", "Email address", "you@example.com", &s.email, |s| &mut s.setup.email, App::setup_next))
        .children(trouble(app, t))
        .child(main_button(t, "next", if s.busy { "One moment…" } else { "Continue" }, s.busy, App::setup_next).mt(6.0));

    let line = |email: &str, key: String, go: fn(&mut App, &str, &mut Tx)| {
        let here = app.accounts.iter().any(|a| a.email == *email && a.status != Status::Denied);
        let line = row()
            .key(key)
            .w_full()
            .h(36.0)
            .px(12.0)
            .gap(8.0)
            .items_center()
            .radius(8.0)
            .child(text(email.to_string()).font(font(13.5, 500.0)).color(if here { t.soft } else { t.text }).truncate().grow(1.0));
        if here {
            line.child(text("Added").font(font(12.5, 500.0)).color(t.soft))
        } else {
            let email = email.to_string();
            line.role("button")
                .label(format!("Add {email}"))
                .focusable(true)
                .fill(t.field)
                .hover(t.hover)
                .press(t.press)
                .child(text("Add").font(font(12.5, 600.0)).color(t.accent))
                .on_press(move |s: &mut App, tx: &mut Tx| go(s, &email, tx))
        }
    };
    let taken = |a: &String| app.accounts.iter().any(|x| x.kind != Kind::Proton && x.email == *a);
    if s.bridge.running && !s.bridge.addresses.is_empty() {
        form = form
            .child(label(t, "In Proton Mail Bridge").mt(14.0))
            .child(para(t, "Bridge is running on this Mac. Add your main Proton address. If Bridge joins your addresses, mail to the others comes with it."));
        for email in s.bridge.addresses.iter().filter(|a| !taken(a)) {
            form = form.child(line(email, format!("bridge-{email}"), App::setup_use_bridge));
        }
    }
    if let Some(found) = &s.found {
        form = form.child(label(t, "In Spark").mt(14.0));
        for email in found {
            form = form.child(line(email, format!("found-{email}"), App::setup_use));
        }
    }
    let mut more = row().w_full().mt(8.0).gap(20.0).justify_center();
    if s.has_spark && s.found.is_none() {
        more = more.child(link(t, "spark", "Use my addresses from Spark", |s, _| s.setup_ask_spark()));
    }
    if first {
        more = more.child(link(t, "practice", "Try it first with a practice inbox", App::start_practice));
    } else {
        more = more.child(link(t, "close-setup", "Go to Inbox", App::close_setup));
    }
    form.child(more)
}

fn who(app: &App, t: &Theme, elsewhere: bool) -> El {
    let d = app.setup.address();
    let d = domain(&d).to_string();
    let why = if app.setup.microsoft {
        format!("Microsoft runs {d}’s mail. It doesn’t take passwords from mail apps, only its own sign-in, which Letters doesn’t have yet. If that’s wrong, choose who does.")
    } else if elsewhere {
        format!("{d} doesn’t seem to use Gmail, iCloud or Proton, the only ones Letters can read so far. If you know it does, choose which.")
    } else {
        format!("Letters couldn’t look up {d}. Choose who runs its mail.")
    };
    col()
        .w_full()
        .gap(10.0)
        .child(title(t, "Whose mail is it?"))
        .child(para(t, &why).mb(6.0))
        .child(
            row()
                .w_full()
                .gap(10.0)
                .child(button(t, "pick-google".into(), "Gmail").grow(1.0).on_press(|s: &mut App, tx: &mut Tx| s.setup_pick(Kind::Google, tx)))
                .child(button(t, "pick-apple".into(), "iCloud").grow(1.0).on_press(|s: &mut App, tx: &mut Tx| s.setup_pick(Kind::Apple, tx)))
                .child(button(t, "pick-proton".into(), "Proton").grow(1.0).on_press(|s: &mut App, tx: &mut Tx| s.setup_pick(Kind::Proton, tx))),
        )
        .child(row().w_full().child(button(t, "pick-other".into(), "Another Service").grow(1.0).on_press(|s: &mut App, tx: &mut Tx| s.setup_pick(Kind::Other, tx))))
        .children(trouble(app, t))
        .child(row().w_full().justify_center().mt(8.0).child(link(t, "back", "Use a different address", App::setup_back)))
}

/// One numbered instruction, with whatever goes with it underneath.
fn step(t: &Theme, n: usize, what: &str, under: Vec<El>) -> El {
    row()
        .w_full()
        .gap(12.0)
        .child(
            el().size(22.0, 22.0)
                .center()
                .radius(11.0)
                .fill(t.accent.alpha(if t.dark { 0.22 } else { 0.12 }))
                .child(text(n.to_string()).font(font(12.0, 700.0)).color(t.accent)),
        )
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(8.0)
                .pt(1.0)
                .child(text(what.to_string()).font(leaded(13.5, 600.0, 20.0)).color(t.text).wrap().w_full())
                .children(under),
        )
}

/// Signing in to Google in the browser. Google wants to know the app first, so the first time has
/// a client to make.
fn browser(app: &App, t: &Theme) -> El {
    let s = &app.setup;
    let email = s.address();
    let again = app.accounts.iter().any(|a| a.email == email);
    // Opened as the account being added, since a browser may hold several.
    let open = |key: &str, name: &str, url: &'static str| {
        let url = format!("{url}?authuser={email}");
        row().w_full().child(button(t, key.into(), name).on_press(move |s: &mut App, tx: &mut Tx| s.setup_open(&url, tx)))
    };
    let mut out = col().w_full().gap(8.0).child(title(t, &email));
    if s.client.is_none() {
        out = out
            .child(para(t, "Google opens in your browser and asks you there, so Letters never sees a password. It wants to know the app first. You do this part once, and it works for your other Google accounts too."))
            .child(col().w_full().gap(18.0).mt(6.0).mb(6.0)
                .child(step(t, 1, "Make a project named Letters", vec![open("google-project", "Open Google Cloud", GOOGLE_PROJECT)]))
                .child(step(t, 2, "Fill in its sign-in page", vec![
                    para(t, "Name it Letters and use your own address. For Audience, choose Internal if you can. If only External is there, choose it."),
                    open("google-name", "Open the Sign-In Page", GOOGLE_NAME),
                ]))
                .child(step(t, 3, "Make a client, with Desktop app as its type", vec![
                    para(t, "Then choose Download JSON."),
                    open("google-client", "Open Clients", GOOGLE_CLIENT),
                ]))
                .child(step(t, 4, "If you chose External, press Publish App", vec![
                    para(t, "Until then Google says access is blocked. It doesn’t need Google’s verification for an app only you use."),
                    open("google-publish", "Open Audience", GOOGLE_AUDIENCE),
                ])))
            .children(trouble(app, t))
            .child(main_button(t, "choose-client", "Choose the Downloaded File…", false, App::choose_client).mt(2.0))
            .child(para(t, "What’s in the file is kept in your Mac’s Keychain. You can delete the file after."));
    } else {
        let (asking, trying) = (s.asking.is_some(), s.trying.is_some());
        out = out
            .child(para(t, "Google opens in your browser. Choose this account there and allow Letters to use its mail. If Google warns that it hasn’t verified the app, choose Advanced, then Go to Letters.").mb(8.0))
            .children(trouble(app, t))
            .child(main_button(t, "ask-google", if trying { "Signing in…" } else if asking { "Waiting for your browser…" } else { "Sign In With Google" }, asking || trying, App::ask_google).mt(2.0))
            .children(asking.then(|| para(t, "If Google says access is blocked because Letters is being tested, press Publish App on its Audience page, then try again. If it names your company’s policy, only its Google administrator can allow it.")))
            .children(asking.then(|| row().w_full().justify_center().child(link(t, "open-audience", "Open the Audience Page", |s, tx| s.setup_open(GOOGLE_AUDIENCE, tx)))))
            .child(para(t, "The key Google gives is kept in your Mac’s Keychain. You can take it back in your Google Account at any time.").mt(2.0))
            .child(row().w_full().justify_center().mt(6.0).child(if asking {
                link(t, "stop-asking", "Stop Waiting", |s, _| s.stop_asking_google())
            } else {
                link(t, "other-client", "Use a different client file", App::choose_client)
            }));
    }
    out.child(row().w_full().gap(20.0).justify_center().mt(6.0)
        .child(link(t, "use-password", "Use an app password", |s, tx| s.use_browser(false, tx)))
        .child(if again { link(t, "close-setup", "Not Now", App::close_setup) } else { link(t, "back", "Use a different address", App::setup_back) }))
}

/// Signing in to a service Letters has no page for.
fn other(app: &App, t: &Theme) -> El {
    let s = &app.setup;
    let (email, f, busy) = (s.address(), &s.servers, s.trying.is_some());
    let known = f.found.is_whole();
    let again = app.accounts.iter().any(|a| a.email == email);
    let url = f.found.password.clone();
    let intro = match (known, url.is_empty()) {
        (true, false) => format!("{} wants a password made for apps. Your usual one won’t work.", f.found.name),
        (true, true) => format!("{} runs this address. Your usual password should work, unless it gives out separate ones for mail apps.", f.found.name),
        _ => "Letters couldn’t find this address’s servers. Your mail service’s help pages have them, usually under IMAP.".into(),
    };
    let mut out = col().w_full().gap(8.0).child(title(t, &email)).child(para(t, &intro));
    if !url.is_empty() {
        out = out.child(row().w_full().child(button(t, "other-password".into(), "Open Its Password Page").on_press(move |s: &mut App, tx: &mut Tx| s.setup_open(&url, tx))));
    }
    if f.open {
        let pair = |a: El, b: El| row().w_full().gap(8.0).child(el().grow(1.0).min_w(0.0).child(a)).child(el().w(84.0).child(b));
        out = out.child(label(t, "Incoming mail server, and its port"))
            .child(pair(input(t, "imap", "Incoming mail server", "imap.example.com", &f.imap, |s| &mut s.setup.servers.imap, App::sign_in), input(t, "imap-port", "Incoming port", "993", &f.imap_port, |s| &mut s.setup.servers.imap_port, App::sign_in)))
            .child(label(t, "Outgoing mail server, and its port"))
            .child(pair(input(t, "smtp", "Outgoing mail server", "smtp.example.com", &f.smtp, |s| &mut s.setup.servers.smtp, App::sign_in), input(t, "smtp-port", "Outgoing port", "465", &f.smtp_port, |s| &mut s.setup.servers.smtp_port, App::sign_in)))
            .child(label(t, "User name, if it isn’t the address"))
            .child(input(t, "imap-user", "User name", &email, &f.user, |s| &mut s.setup.servers.user, App::sign_in));
    }
    out.child(label(t, "Password").mt(4.0))
        .child(input(t, "password", "Password", "", &s.password, |s| &mut s.setup.password, App::sign_in))
        .children(trouble(app, t))
        .child(main_button(t, "sign-in", if busy { "Signing in…" } else { "Sign In" }, busy, App::sign_in).mt(2.0))
        .child(para(t, &if f.open { "The password only goes over an encrypted connection to a server that proves its name. It’s kept in your Mac’s Keychain.".to_string() } else { format!("The password goes to {}, encrypted, and is kept in your Mac’s Keychain.", f.found.imap) }).mt(2.0))
        .child(row().w_full().gap(20.0).justify_center().mt(6.0)
            .children((!f.open).then(|| link(t, "change-servers", "Change the Servers", |s, _| s.setup.servers.open = true)))
            .child(if again { link(t, "close-setup", "Not Now", App::close_setup) } else { link(t, "back", "Use a different address", App::setup_back) }))
}

fn password(app: &App, t: &Theme, kind: Kind) -> El {
    let s = &app.setup;
    let email = s.address();
    let busy = s.trying.is_some();
    let secret = |hint: &str| {
        input(t, "password", "App password", hint, &s.password, |s| &mut s.setup.password, App::sign_in)
    };
    let open = |name: &str, url: &'static str| {
        row().w_full().child(
            button(t, format!("open-{url}"), name).on_press(move |s: &mut App, tx: &mut Tx| s.setup_open(url, tx)),
        )
    };
    let mut steps = col().w_full().gap(18.0).mt(6.0).mb(6.0);
    let intro;
    match kind {
        // It has a page of its own.
        Kind::Other => return other(app, t),
        Kind::Google => {
            intro = "Gmail wants an app password here: 16 letters that work only for Letters. Your usual password won’t work.";
            let mut one = vec![
                para(t, "Check it’s showing the right account. If it says the setting isn’t available, turn on 2-Step Verification first."),
                row()
                    .w_full()
                    .gap(16.0)
                    .items_center()
                    .child(
                        button(t, "get-password".into(), "Open App Passwords")
                            .on_press(|s: &mut App, tx: &mut Tx| s.setup_open(GOOGLE_PASSWORDS, tx)),
                    )
                    .child(link(t, "two-step", "2-Step Verification", |s, tx| s.setup_open(GOOGLE_TWO_STEP, tx))),
            ];
            if Kind::of_address(&email).is_none() {
                one.push(para(t, "A work account may not have app passwords at all. Then sign in with Google instead."));
            }
            steps = steps
                .child(row().w_full().child(link(t, "use-browser", "Sign in with Google instead", |s, tx| s.use_browser(true, tx))))
                .child(step(t, 1, "Open Google’s app passwords page", one))
                .child(step(t, 2, "Type Letters as the name, then choose Create", vec![
                    para(t, "Google shows the 16 letters once. Copy them."),
                ]))
                .child(step(t, 3, "Paste them here", vec![secret("abcd efgh ijkl mnop")]));
        }
        Kind::Proton => {
            intro = "Proton keeps mail encrypted, so other apps read it through Proton Mail Bridge, a small app that runs on this Mac. It needs a paid Proton plan.";
            let first = if s.bridge.running {
                step(t, 1, "Bridge is running", vec![row().w_full().child(button(t, "open-bridge".into(), "Show Bridge").on_press(App::open_bridge))])
            } else if s.bridge.installed {
                step(t, 1, "Open Bridge and sign in to it", vec![row().w_full().child(button(t, "open-bridge".into(), "Open Bridge").on_press(App::open_bridge))])
            } else {
                step(t, 1, "Install Bridge and sign in to it", vec![
                    para(t, "Leave it running. It can open by itself when your Mac starts."),
                    open("Get Proton Mail Bridge", PROTON_BRIDGE),
                ])
            };
            steps = steps
                .child(first)
                .child(step(t, 2, "Choose your account in Bridge, then Mailbox Details", vec![
                    para(t, "Copy the password there. Bridge makes it up for apps like this one."),
                ]))
                .child(step(t, 3, "Paste it here", vec![secret("The password from Bridge")]));
            if let Some(who) = &s.bridge.blocked {
                steps = steps.child(para(t, &format!(
                    "You can read mail now, but not send it: {who} is using port {}, which Bridge sends through. In Bridge’s settings, change the SMTP port, and Letters will find it.",
                    crate::bridge::SMTP
                )));
            }
        }
        Kind::Apple => {
            intro = "iCloud wants an app-specific password here, one that works only for Letters. Your Apple Account password won’t work.";
            steps = steps
                .child(step(t, 1, "Open your Apple Account page", vec![
                    para(t, "Sign in, then choose Sign-In and Security, then App-Specific Passwords."),
                    open("Open Apple Account", APPLE_ACCOUNT),
                ]))
                .child(step(t, 2, "Generate a password and name it Letters", vec![
                    para(t, "Copy what Apple shows you. It needs two-factor authentication, which most accounts have on."),
                ]));
            let mut n = 3;
            if s.needs_login() {
                steps = steps.child(step(t, n, "Enter your @icloud.com address", vec![
                    para(t, &format!(
                        "It’s only for signing in. Your mail here is still {}. Find it in iCloud Mail’s settings, under Accounts.",
                        email
                    )),
                    input(t, "login", "iCloud address", "you@icloud.com", &s.login, |s| &mut s.setup.login, App::sign_in),
                    row().w_full().child(link(t, "find-icloud", "Open iCloud Mail to look", |s, tx| s.setup_open(APPLE_MAIL, tx))),
                ]));
                n += 1;
            }
            steps = steps.child(step(t, n, "Paste the password here", vec![secret("abcd-efgh-ijkl-mnop")]));
        }
    }
    let again = app.accounts.iter().any(|a| a.email == email);
    col()
        .w_full()
        .gap(8.0)
        .child(title(t, &email))
        .child(para(t, intro))
        .child(steps)
        .children(trouble(app, t))
        .child(main_button(t, "sign-in", if busy { "Signing in…" } else { "Sign In" }, busy, App::sign_in).mt(2.0))
        .child(para(t, "The password is kept in your Mac’s Keychain.").mt(2.0))
        .child(
            row().w_full().gap(20.0).justify_center().mt(6.0).child(if again {
                link(t, "close-setup", "Not Now", App::close_setup)
            } else {
                link(t, "back", "Use a different address", App::setup_back)
            }),
        )
}
