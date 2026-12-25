//! A made-up company with a few thousand believable things of every kind: a small
//! boat yard with a harbor, a web shop, and people who write a lot.

use super::chance::Chance;
use super::world::*;
use nbk_core::{Level, Time};
use nbk_driver::{Fields, Piece, json};

pub const PEOPLE: [(&str, &str, bool); 8] = [
    ("dana", "Dana Reyes", false),
    ("sam", "Sam Okafor", false),
    ("lee", "Lee Tanaka", false),
    ("mia", "Mia Lindström", false),
    ("jonas", "Jonas Müller", false),
    ("ana", "Ana Sofía Prieto", false),
    ("tom", "Tom Baker", false),
    ("claude", "Claude", true),
];

/// Things that fill the place, and say what such things say.
const TOPICS: [&str; 30] = [
    "the slipway repair",
    "winter storage",
    "the crane inspection",
    "mooring fees",
    "the fuel dock",
    "engine spare parts",
    "the sailing school",
    "summer staff",
    "the café menu",
    "insurance",
    "the new website",
    "guest berths",
    "waste water",
    "the ferry timetable",
    "life jackets",
    "the boat show",
    "electric boats",
    "the sea wall",
    "parking",
    "the tool shed",
    "paint",
    "the workshop roof",
    "safety training",
    "the regatta",
    "customer refunds",
    "the newsletter",
    "a broken pump",
    "shore power",
    "the tide gauge",
    "membership cards",
];
const VERBS: [&str; 12] = [
    "is delayed until next week",
    "needs a decision",
    "costs more than we thought",
    "is done",
    "was moved to Thursday",
    "looks good to me",
    "is still open",
    "has to be checked again",
    "went well",
    "needs two more people",
    "is waiting for a part",
    "should be cheaper next year",
];
const EXTRA: [&str; 14] = [
    "Can somebody call them?",
    "I will write it down.",
    "Thanks, everybody.",
    "The numbers are in the usual folder.",
    "Let us talk on Monday.",
    "Photos follow.",
    "No rush.",
    "Please have a look before lunch.",
    "That was a long day.",
    "The old plan does not work anymore.",
    "I asked twice.",
    "We said the same last year.",
    "The invoice is on its way.",
    "Who has the keys?",
];

fn line(chance: &mut Chance) -> String {
    format!("{} {}.", chance.pick(&TOPICS), chance.pick(&VERBS))
}

fn lines(chance: &mut Chance, count: usize) -> String {
    let one = |chance: &mut Chance| match chance.below(3) {
        0 => (*chance.pick(&EXTRA)).to_owned(),
        _ => line(chance),
    };
    (0..count)
        .map(|_| one(chance))
        .collect::<Vec<_>>()
        .join(" ")
}

fn facts(all: nbk_driver::Value) -> Fields {
    all.as_object().cloned().unwrap_or_default()
}

/// How long ago, in days.
type Ago = i64;

struct Maker {
    world: World,
    chance: Chance,
}

impl Maker {
    fn at(&self, ago: Ago) {
        self.world.with(|state| state.now = NOW - ago * DAY);
    }

    fn folder(&self, id: &str, parent: &str, name: &str) {
        self.world.node(id, Some(parent), name, "folder");
    }

    fn file(&self, id: &str, parent: &str, name: &str, by: &str, ago: Ago, text: &str) {
        self.at(ago);
        self.world.node(id, Some(parent), name, "file");
        let by = super::world::id(by);
        self.world.edit(id, |node| node.spot.people = vec![by]);
        if !text.is_empty() {
            self.world.write(id, name, text);
        }
    }

    fn mail(
        &self,
        id: &str,
        from: (&str, &str),
        subject: &str,
        ago: Ago,
        text: &str,
        file: Option<&str>,
    ) {
        self.at(ago);
        let mut about =
            json!({"from": from.1, "to": ["office@harbor.example"], "folders": ["inbox"]});
        if file.is_some() {
            about["has"] = json!(["file"]);
        }
        let name = file.unwrap_or_default();
        let piece = Piece {
            title: subject.into(),
            text: format!(
                "{} <{}>\noffice@harbor.example\n{text}\n{name}",
                from.0, from.1
            ),
            when: Some(NOW - ago * DAY),
            facts: facts(about),
            ..Piece::default()
        };
        self.world
            .put("inbox", &format!("#message/{id}"), None, piece);
    }

    fn say(&self, channel: &str, id: &str, from: &str, ago: Ago, text: &str, has: &[&str]) {
        self.at(ago);
        let piece = Piece {
            title: text.chars().take(80).collect(),
            text: text.into(),
            when: Some(NOW - ago * DAY),
            facts: facts(json!({"from": from, "has": has})),
            ..Piece::default()
        };
        self.world
            .put(channel, &format!("#message/{id}"), None, piece);
    }

    fn event(&self, calendar: &str, id: &str, title: &str, ago: Ago, place: &str) {
        self.at(ago.max(0) + 20);
        let piece = Piece {
            title: title.into(),
            text: place.into(),
            when: Some(NOW - ago * DAY),
            ..Piece::default()
        };
        self.world
            .put(calendar, &format!("#event/{id}"), None, piece);
    }

    fn task(&self, id: &str, title: &str, who: &str, status: &str, ago: Ago, text: &str) {
        self.at(ago);
        let done = status == "Done";
        let piece = Piece {
            title: title.into(),
            text: format!("{status}\n{text}"),
            when: None,
            facts: facts(json!({"status": status, "who": who, "done": done})),
            ..Piece::default()
        };
        self.world.put("tasks", &format!("#row/{id}"), None, piece);
    }

    /// Everything that is there so that the rest is hard to find.
    fn fill(&mut self) {
        for nr in 0..900 {
            let ago = self.chance.below(700) as Ago;
            let from = PEOPLE[self.chance.below(8)].0;
            let channel = *self.chance.pick(&["general", "yard", "shop"]);
            let count = 1 + self.chance.below(3);
            let text = lines(&mut self.chance, count);
            self.say(channel, &format!("f{nr}"), from, ago, &text, &[]);
        }
        let companies = [
            ("Nordic Marine", "sales@nordicmarine.example"),
            ("Baltic Paint", "orders@balticpaint.example"),
            ("City of Westport", "office@westport.example"),
            ("Kim Novak", "kim@novak.example"),
            ("Pump and Pipe", "service@pumpandpipe.example"),
        ];
        for nr in 0..700 {
            let ago = self.chance.below(900) as Ago;
            let topic = *self.chance.pick(&TOPICS);
            let subject = match self.chance.below(4) {
                0 => format!("Re: {topic}"),
                1 => format!("Question about {topic}"),
                2 => format!("Invoice {}", 4000 + nr),
                _ => format!("News on {topic}"),
            };
            let from = *self.chance.pick(&companies);
            let count = 2 + self.chance.below(6);
            let text = lines(&mut self.chance, count);
            let file = subject.starts_with("Invoice").then_some("invoice.pdf");
            self.mail(&format!("f{nr}"), from, &subject, ago, &text, file);
        }
        for nr in 0..700 {
            let ago = self.chance.below(1000) as Ago;
            let folder = *self.chance.pick(&[
                "reports", "photos", "website", "finance", "boats", "archive",
            ]);
            let topic = self
                .chance
                .pick(&TOPICS)
                .trim_start_matches("the ")
                .to_owned();
            let (name, text) = match folder {
                "photos" => (format!("IMG_{}.jpg", 2000 + nr), String::new()),
                "finance" => (format!("{topic} {}.csv", 2023 + nr % 4), String::new()),
                _ => {
                    let count = 3 + self.chance.below(12);
                    (
                        format!("{topic} {}.md", nr % 9 + 1),
                        lines(&mut self.chance, count),
                    )
                }
            };
            let by = PEOPLE[self.chance.below(8)].0;
            self.file(&format!("f{nr}"), folder, &name, by, ago, &text);
        }
        for nr in 0..250 {
            let ago = self.chance.below(700) as Ago - 90;
            let topic = *self.chance.pick(&TOPICS);
            let title = match self.chance.below(3) {
                0 => format!("Call about {topic}"),
                1 => format!("Meeting: {topic}"),
                _ => format!("Check {topic}"),
            };
            self.event("calendar", &format!("f{nr}"), &title, ago, "Office");
        }
        for nr in 0..300 {
            let ago = self.chance.below(500) as Ago;
            let topic = *self.chance.pick(&TOPICS);
            let who = PEOPLE[self.chance.below(8)].0;
            let status = *self.chance.pick(&["Open", "In progress", "Done"]);
            let text = lines(&mut self.chance, 2);
            self.task(
                &format!("f{nr}"),
                &format!("Sort out {topic}"),
                who,
                status,
                ago,
                &text,
            );
        }
        for week in 0..60 {
            self.event(
                "calendar",
                &format!("week{week}"),
                "Weekly standup",
                week * 7 - 21,
                "Harbor office",
            );
            let id = format!("notes{week}");
            let text = lines(&mut self.chance, 5);
            let name = format!("Weekly notes {}.md", 100 - week);
            self.file(&id, "reports", &name, "mia", week * 7, &text);
        }
    }

    /// The things somebody will look for.
    fn place(&self) {
        let file = |id: &str, parent: &str, name: &str, by: &str, ago: Ago, text: &str| {
            self.file(id, parent, name, by, ago, text);
        };
        file(
            "handbook",
            "top",
            "Handbook.md",
            "dana",
            40,
            "How we work here. Opening hours are nine to six. Whoever closes the yard checks the crane, the fuel dock and the gate. Sick leave: tell Dana before eight. Expenses are paid back within two weeks.",
        );
        file(
            "lease",
            "finance",
            "Harbor lease 2024 signed.pdf",
            "dana",
            600,
            "Lease agreement between the City of Westport and the boat yard. The term is ten years. The tenant keeps the sea wall in good order.",
        );
        file(
            "lease_draft",
            "finance",
            "Harbor lease 2024 draft.pdf",
            "dana",
            640,
            "Draft of the lease agreement. The term is five years.",
        );
        file(
            "budget26",
            "finance",
            "Budget 2026.xlsx",
            "sam",
            30,
            "Income Expenses Payroll Fuel Repairs Marketing Total",
        );
        file(
            "budget25",
            "finance",
            "Budget 2025.xlsx",
            "sam",
            390,
            "Income Expenses Payroll Fuel Repairs Marketing Total",
        );
        file(
            "payroll",
            "finance",
            "Payroll December.csv",
            "sam",
            5,
            "Name Hours Rate Total",
        );
        file(
            "readme",
            "website",
            "README.md",
            "claude",
            12,
            "The web shop. Run pnpm install and then pnpm dev. Deploys go out on Fridays.",
        );
        file(
            "deploy",
            "website",
            "deploy.sh",
            "claude",
            100,
            "#!/bin/sh\nset -e\npnpm build\nrsync dist/ shop@server:/srv/shop",
        );
        file(
            "checkout",
            "website",
            "checkoutFlow.ts",
            "claude",
            9,
            "export function applyVoucherCode(cart: Cart, code: string) { return cart.discount(lookup(code)); }",
        );
        file(
            "harbormaster",
            "website",
            "HarborMaster.tsx",
            "claude",
            200,
            "export function HarborMaster() { return <BerthMap/>; }",
        );
        file("beach", "photos", "IMG_9071.jpg", "ana", 130, "");
        file("logo", "website", "logo-dark.svg", "ana", 300, "");
        file(
            "hafen",
            "archive",
            "Hafenordnung.md",
            "jonas",
            800,
            "Die Hafenordnung gilt für alle Gäste. Anlegen ist nur an den Gastliegeplätzen erlaubt. Der Hafenmeister führt das Liegeplatzverzeichnis.",
        );
        file(
            "winterplan",
            "boats",
            "Winterlagerplan.md",
            "jonas",
            70,
            "Halle zwei ist voll. Die großen Yachten kommen in Halle drei.",
        );
        file(
            "tokyo",
            "archive",
            "東京ボートショー報告.md",
            "lee",
            260,
            "東京国際展示場で開催されたボートショーの報告です。電動ボートが人気でした。",
        );
        file(
            "recipe",
            "archive",
            "Crème brûlée for the party.md",
            "ana",
            220,
            "Six eggs, cream, vanilla and sugar. Bake it slowly.",
        );
        file(
            "smorgas",
            "archive",
            "Smörgåsbord list.md",
            "mia",
            210,
            "Herring, rye bread, cheese, meatballs.",
        );
        file(
            "vendor",
            "finance",
            "Vendor contacts.md",
            "tom",
            90,
            "Nordic Marine: Ingrid, extension 14. Baltic Paint: ask for Piotr. Crane service: Westport Lifting, ask for Agnes.",
        );
        file(
            "wifi",
            "top",
            "Guest wifi.md",
            "tom",
            500,
            "Network HarborGuests. The password is on the board in the café and changes every month.",
        );
        file(
            "evac",
            "top",
            "Fire and evacuation plan.pdf",
            "tom",
            450,
            "In case of fire leave through the north gate and gather at the flagpole.",
        );
        file(
            "q3",
            "reports",
            "Q3 report.md",
            "mia",
            85,
            "Revenue grew by twelve percent. The sailing school had its best summer. Fuel sales fell.",
        );
        file(
            "q2",
            "reports",
            "Q2 report.md",
            "mia",
            175,
            "Revenue was flat. The boat show brought forty new customers.",
        );
        file(
            "minutes",
            "reports",
            "Board meeting minutes November.md",
            "dana",
            38,
            "Present: Dana, Sam, Mia. The board approved the purchase of an electric ferry. Next meeting in February.",
        );
        file(
            "survey",
            "reports",
            "Customer survey results.md",
            "ana",
            55,
            "Two hundred answers. People love the café and dislike the parking. Showers were mentioned thirty times.",
        );
        file(
            "pricing",
            "finance",
            "Pricing.md",
            "sam",
            20,
            "A berth for the night is 32. Winter storage is 18 per square meter. Members get ten percent off.",
        );
        file(
            "bluebird",
            "boats",
            "Bluebird.md",
            "tom",
            25,
            "Wooden sloop from 1962, owner Kim Novak. Osmosis below the waterline. Mast stored in rack seven.",
        );
        file(
            "albatross",
            "boats",
            "Albatross.md",
            "tom",
            140,
            "Steel ketch, owner Per Holm. New engine in spring.",
        );
        file(
            "todo",
            "dana",
            "My list.md",
            "dana",
            1,
            "Call the dentist. Buy a present for Lee. Renew the passport.",
        );
        file(
            "cv",
            "dana",
            "Application Zoë Vandermeer.pdf",
            "dana",
            15,
            "Dear Dana, I would like to work as a sail maker. References are attached.",
        );

        let nordic = ("Ingrid Solberg", "ingrid@nordicmarine.example");
        let city = ("City of Westport", "permits@westport.example");
        let kim = ("Kim Novak", "kim@novak.example");
        self.mail("ferry", nordic, "Offer: electric ferry, 40 seats", 45, "Dear Dana, here is our offer for the electric ferry with forty seats. The price includes delivery and charging equipment. It is valid until the end of January.", Some("offer-ferry.pdf"));
        self.mail("permit", city, "Building permit 2217/B granted", 28, "The permit for the workshop roof was granted. Work may begin after the first of March.", Some("permit.pdf"));
        self.mail("mast", kim, "Bluebird's mast", 22, "Hello, is the mast of the Bluebird still in your rack? I would like to have it varnished before spring.", None);
        self.mail(
            "flight",
            ("Skyward", "bookings@skyward.example"),
            "Your booking QX7R2L",
            18,
            "Your flight to Gothenburg leaves on 14 January at 07:40. Bags are included.",
            None,
        );
        self.mail(
            "claim",
            ("Seaguard Insurance", "claims@seaguard.example"),
            "Storm damage claim 88-1204",
            65,
            "We received your claim for the storm damage to pontoon C. An assessor will visit you.",
            Some("claim form.pdf"),
        );
        self.mail("reset", ("Shop", "no-reply@shop.example"), "Reset your password", 3, "Somebody asked to reset the password for the shop. If this was not you, ignore this mail.", None);

        self.say(
            "general",
            "keys",
            "tom",
            2,
            "The spare keys for the crane are in the red box behind the counter.",
            &[],
        );
        self.say(
            "general",
            "baby",
            "mia",
            60,
            "Astrid was born last night! Both are fine and very tired.",
            &["picture"],
        );
        self.say(
            "yard",
            "leak",
            "jonas",
            6,
            "Pontoon C is leaking again, see the picture. We closed it for guests.",
            &["file"],
        );
        self.say("shop", "voucher", "claude", 8, "The voucher code bug is fixed: codes with a lowercase letter were refused. It goes out on Friday.", &[]);
        self.say("shop", "outage", "claude", 120, "The shop was down for eleven minutes because the certificate had expired. It renews by itself now.", &["link"]);
        self.say(
            "general",
            "party",
            "ana",
            14,
            "Christmas party is on the 18th at six, in the café. Bring something to eat!",
            &[],
        );
        self.say(
            "dm",
            "surprise",
            "sam",
            4,
            "Do not tell Lee: the surprise party is at my place on Saturday.",
            &[],
        );

        self.event(
            "calendar",
            "ferrydemo",
            "Test ride: electric ferry",
            -20,
            "Fuel dock",
        );
        self.event(
            "calendar",
            "boatshow",
            "Gothenburg boat show",
            -22,
            "Svenska Mässan",
        );
        self.event("calendar", "dentist", "Dentist", -6, "Station Road 4");
        self.event(
            "calendar",
            "crane",
            "Crane inspection by Westport Lifting",
            -9,
            "Yard",
        );
        self.event(
            "calendar",
            "regatta25",
            "Summer regatta",
            170,
            "Outer harbor",
        );
        self.event(
            "calendar",
            "regatta26",
            "Summer regatta",
            -200,
            "Outer harbor",
        );

        self.task(
            "roof",
            "Order trusses for the workshop roof",
            "jonas",
            "Open",
            10,
            "Needs the permit first.",
        );
        self.task(
            "pontoon",
            "Repair pontoon C",
            "tom",
            "In progress",
            6,
            "Two floats have to be replaced.",
        );
        self.task(
            "certs",
            "Renew the certificate for the shop",
            "claude",
            "Done",
            119,
            "Automatic from now on.",
        );
        self.task(
            "showers",
            "Fix the showers in the guest house",
            "tom",
            "Open",
            33,
            "Cold water only since the storm.",
        );
        self.task(
            "translate",
            "Translate the guest leaflet into Swedish",
            "mia",
            "Open",
            16,
            "",
        );
    }
}

/// The company. Dana runs it, and everybody but Tom can open the finances.
pub fn office() -> World {
    let world = World::new();
    for (id, name, avatar) in PEOPLE {
        world.user(id, name, avatar);
    }
    let mut maker = Maker {
        world,
        chance: Chance::new(2026),
    };
    maker.at(1000 as Time);
    for (id, name) in [
        ("reports", "Reports"),
        ("photos", "Photos"),
        ("website", "Website"),
        ("finance", "Finance"),
        ("boats", "Boats"),
        ("archive", "Archive"),
    ] {
        maker.folder(id, "top", name);
    }
    for (id, parent, name, kind) in [
        ("inbox", "top", "Office inbox", "inbox"),
        ("calendar", "top", "Harbor calendar", "calendar"),
        ("tasks", "top", "Tasks", "table"),
        ("general", "top", "general", "channel"),
        ("yard", "top", "yard", "channel"),
        ("shop", "top", "shop", "channel"),
        ("dm", "sam", "Sam and Dana", "channel"),
    ] {
        maker.world.node(id, Some(parent), name, kind);
    }
    let world = &maker.world;
    world.share("top", "dana", Some(share(Level::Admin)));
    for (id, ..) in PEOPLE.iter().skip(1) {
        world.share("top", id, Some(share(Level::Write)));
    }
    world.edit("finance", |node| node.spot.gate = crate::Gate::Limited);
    world.share("finance", "sam", Some(share(Level::Write)));
    world.share("dm", "dana", Some(share(Level::Write)));
    maker.fill();
    maker.place();
    maker.at(0);
    maker.world
}
