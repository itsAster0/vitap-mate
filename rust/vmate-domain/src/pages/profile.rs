//! Ready-to-draw student profile and mentor view records. Zero I/O.

/// The signed-in student's profile and mentor, ready to draw.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct Profile {
    /// In title case.
    pub name: String,
    /// Up to two letters.
    pub initials: String,
    pub registration_number: String,
    pub program: String,
    pub school: String,
    /// VTOP's photo as base64 JPEG; empty without one.
    pub photo: String,
    pub hostel: Option<Hostel>,
    /// VIT email, mobile, parent WhatsApp, personal email.
    pub contacts: Vec<Contact>,
    pub addresses: Vec<Address>,
    pub parents: Vec<Parent>,
    /// Every field the cards above do not show, by VTOP's section.
    pub details: Vec<DetailSection>,
    pub mentor: Option<Mentor>,
    /// Unix seconds.
    pub updated_at: i64,
}

/// "MH-2 · Room 101" over "4 Bed AC · Non-Veg Mess".
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct Hostel {
    pub title: String,
    pub line: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum ContactKind {
    Phone,
    Email,
    WhatsApp,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct Contact {
    pub label: String,
    pub value: String,
    pub kind: ContactKind,
}

/// One address as a line of text.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct Address {
    pub title: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct Parent {
    /// "Father", "Mother", "Guardian".
    pub relation: String,
    pub name: Option<String>,
    pub initials: String,
    pub occupation: Option<String>,
    pub contacts: Vec<Contact>,
    /// The other fields with a value.
    pub more: Vec<Field>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct Field {
    /// In sentence case: "Date of birth".
    pub label: String,
    /// In title case, as shown.
    pub value: String,
    /// VTOP's value, for copying.
    pub raw: String,
    /// An Aadhaar number: shown masked until tapped.
    pub secret: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct FieldGroup {
    /// VTOP's sub-heading; empty for a section's first group.
    pub title: String,
    pub fields: Vec<Field>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct DetailSection {
    /// "Personal details", "Education".
    pub title: String,
    pub groups: Vec<FieldGroup>,
    pub count: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct Mentor {
    /// None when no mentor is assigned.
    pub name: Option<String>,
    pub initials: String,
    /// Designation, department.
    pub lines: Vec<String>,
    pub cabin: Option<String>,
    pub contacts: Vec<Contact>,
    pub more: Vec<Field>,
    /// VTOP drops them after a week.
    pub messages: Vec<MentorMessage>,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct MentorMessage {
    pub body: String,
    /// The other columns: "Date: 01-Nov-2026".
    pub meta: Vec<String>,
}
