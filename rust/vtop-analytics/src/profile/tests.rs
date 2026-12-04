use super::*;

fn field(label: &str, value: &str) -> ProfileField {
    ProfileField {
        label: label.into(),
        value: value.into(),
    }
}

fn group(title: &str, fields: Vec<ProfileField>) -> ProfileGroup {
    ProfileGroup {
        title: title.into(),
        fields,
    }
}

fn profile() -> StudentProfile {
    use vtop_proto::types::ProfileSection;
    StudentProfile {
        name: "PRIYA SHARMA".into(),
        registration_number: "22BCE0001".into(),
        vit_email: "a.b@vitapstudent.ac.in".into(),
        program: "B.Tech".into(),
        school: "SCOPE".into(),
        photo: String::new(),
        sections: vec![
            ProfileSection {
                title: "PERSONAL INFORMATION".into(),
                groups: vec![
                    group(
                        "",
                        vec![
                            field("STUDENT NAME", "PRIYA SHARMA"),
                            field("DATE OF BIRTH", "01-JAN-2000"),
                            field("MOBILE NUMBER", "9876543210"),
                            field("AADHAR NUMBER", "123412341234"),
                            field("NATIVE LANGUAGE", "-"),
                        ],
                    ),
                    group(
                        "CURRENT ADDRESS",
                        vec![
                            field("STREET", "2ND FLOOR,SAMPLE APARTMENTS"),
                            field("CITY", "AMARAVATI"),
                            field("STATE", "ANDHRA PRADESH"),
                            field("PINCODE", "522000"),
                            field("COUNTRY", "INDIA"),
                            field("EMAIL", "me@example.com"),
                        ],
                    ),
                ],
            },
            ProfileSection {
                title: "FAMILY INFORMATION".into(),
                groups: vec![group(
                    "FATHER DETAILS",
                    vec![
                        field("FATHER NAME", "RAVI SHARMA"),
                        field("OCCUPATION", "BUSINESS"),
                        field("MOBILE NUMBER", "9000000000"),
                        field("ANNUAL INCOME", "500000"),
                    ],
                )],
            },
            ProfileSection {
                title: "PROCTOR INFORMATION".into(),
                groups: vec![group("", vec![field("FACULTY NAME", "X")])],
            },
            ProfileSection {
                title: "HOSTEL INFORMATION".into(),
                groups: vec![group(
                    "",
                    vec![
                        field("BLOCK NAME", "MH-2 (MH-2) (MH-2 - Block )"),
                        field("ROOM NO.", "101"),
                        field("BED TYPE", "4- BED -AC"),
                        field("MESS INFORMATION", "Non-Veg Mess Fee - "),
                    ],
                )],
            },
        ],
        update_time: 7,
    }
}

#[test]
fn the_layout_picks_cards_and_keeps_the_rest() {
    let p = Profile::new(profile(), None);
    assert_eq!(
        (p.name.as_str(), p.initials.as_str()),
        ("Priya Sharma", "PS")
    );
    assert_eq!(
        p.hostel,
        Some(Hostel {
            title: "MH-2 · Room 101".into(),
            line: Some("4 Bed AC · Non-Veg Mess".into())
        })
    );
    let contacts: Vec<_> = p
        .contacts
        .iter()
        .map(|c| (c.label.as_str(), c.kind))
        .collect();
    assert_eq!(
        contacts,
        [
            ("VIT email", ContactKind::Email),
            ("Mobile", ContactKind::Phone),
            ("Personal email", ContactKind::Email)
        ]
    );
    assert_eq!(p.addresses[0].title, "Current");
    assert_eq!(
        p.addresses[0].text,
        "2nd Floor, Sample Apartments, Amaravati, Andhra Pradesh 522000, India"
    );
    let father = &p.parents[0];
    assert_eq!(
        (father.relation.as_str(), father.name.as_deref()),
        ("Father", Some("Ravi Sharma"))
    );
    assert_eq!(father.more.len(), 1);
    // Personal details lose the name and mobile and the empty field;
    // the proctor and hostel sections are not details.
    let personal = &p.details[0];
    assert_eq!(
        (personal.title.as_str(), personal.count),
        ("Personal details", 2)
    );
    assert!(personal.groups[0].fields[1].secret);
    assert_eq!(p.details.len(), 1, "family keeps only its parents");
}

#[test]
fn mentor_and_messages() {
    let data = MentorData {
        details: vec![
            field("Faculty Name", "Dr. A B"),
            field("Faculty Designation", "Assistant Professor"),
            field("Cabin", "AB1-201"),
            field("Faculty Email", "ab@vitap.ac.in"),
            field("Faculty Intercom", "1234"),
        ],
        messages: vec![vtop_proto::types::MentorMessage {
            fields: vec![
                field("Sl.No.", "1"),
                field("Date", "01-Nov-2026"),
                field("Message", "Meet me"),
            ],
        }],
        update_time: 3,
    };
    let m = Mentor::of(data);
    assert_eq!(
        (m.name.as_deref(), m.initials.as_str()),
        (Some("Dr. A B"), "DA")
    );
    assert_eq!(m.cabin.as_deref(), Some("AB1-201"));
    assert_eq!(m.more.len(), 1);
    assert_eq!(m.messages[0].body, "Meet me");
    assert_eq!(m.messages[0].meta, ["Date: 01-Nov-2026"]);
}

#[test]
fn text() {
    assert_eq!(
        nice_case("BOARD OF INTERMEDIATE EDUCATION"),
        "Board of Intermediate Education"
    );
    assert_eq!(nice_case("OC"), "OC");
    assert_eq!(nice_case("Mixed Case"), "Mixed Case");
    assert_eq!(
        nice_label("EMP.ID(IF EMPLOYED IN VIT)"),
        "Emp. ID (if employed in VIT)"
    );
    assert_eq!(details_title("EDUCATIONAL INFORMATION"), "Education");
    assert!(!has_value(" n/a ") && has_value("0"));
    assert!(is_serial("Sl.No.") && !is_serial("Name"));
}
