//! Manifests of the widgets that ship with ARC. They go through the same
//! registry validation and permission checks as any other widget
//! ("dogfooding", ADR-0007). Their presentations live in
//! `frontend/src/widgets/builtin/`.

use arc_contracts::{
    WIDGET_SDK_VERSION, WhenHidden, WidgetManifest, WidgetPresentation, WidgetProviderId,
    WidgetSettingKind, WidgetSettingOption, WidgetSettingSpec, WidgetSize, WidgetUpdate,
};

const VERSION: &str = "0.1.0";
const PUBLISHER: &str = "ARC";

fn manifest(id: &str, name: &str, description: &str, icon: &str) -> WidgetManifest {
    WidgetManifest {
        id: id.into(),
        sdk: WIDGET_SDK_VERSION.into(),
        version: VERSION.into(),
        name: name.into(),
        description: description.into(),
        publisher: PUBLISHER.into(),
        icon: icon.into(),
        presentations: vec![WidgetPresentation::Compact, WidgetPresentation::Expanded],
        sizes: vec![WidgetSize::S, WidgetSize::M, WidgetSize::L],
        default_size: WidgetSize::S,
        permissions: Vec::new(),
        provider: None,
        update: WidgetUpdate {
            when_hidden: WhenHidden::Pause,
        },
        settings: Vec::new(),
        state_max_bytes: 0,
    }
}

/// A choice setting from (value, label) pairs; the first is the default.
fn choice(key: &str, label: &str, options: &[(&str, &str)]) -> WidgetSettingSpec {
    WidgetSettingSpec {
        key: key.into(),
        label: label.into(),
        kind: WidgetSettingKind::Choice {
            options: options
                .iter()
                .map(|(value, label)| WidgetSettingOption {
                    value: (*value).into(),
                    label: (*label).into(),
                })
                .collect(),
        },
        default: options
            .first()
            .map(|(v, _)| (*v).into())
            .unwrap_or_default(),
    }
}

/// Time zones offered by the clock widget: (IANA id, label).
pub const CLOCK_ZONES: &[(&str, &str)] = &[
    ("UTC", "UTC"),
    ("Europe/London", "Лондон"),
    ("Europe/Berlin", "Берлин"),
    ("Europe/Moscow", "Москва"),
    ("Asia/Dubai", "Дубай"),
    ("Asia/Kolkata", "Дели"),
    ("Asia/Shanghai", "Пекин"),
    ("Asia/Tokyo", "Токио"),
    ("Australia/Sydney", "Сидней"),
    ("America/New_York", "Нью-Йорк"),
    ("America/Chicago", "Чикаго"),
    ("America/Los_Angeles", "Лос-Анджелес"),
];

/// A second time zone. Frontend only: no provider, no permissions.
pub fn clock() -> WidgetManifest {
    let mut m = manifest(
        "arc.clock",
        "Часы",
        "Время в другом часовом поясе.",
        "clock",
    );
    m.settings = vec![
        WidgetSettingSpec {
            key: "timeZone".into(),
            label: "Часовой пояс".into(),
            kind: WidgetSettingKind::Choice {
                options: CLOCK_ZONES
                    .iter()
                    .map(|(value, label)| WidgetSettingOption {
                        value: (*value).into(),
                        label: (*label).into(),
                    })
                    .collect(),
            },
            default: "UTC".into(),
        },
        WidgetSettingSpec {
            key: "label".into(),
            label: "Подпись".into(),
            kind: WidgetSettingKind::Text { max_len: 24 },
            default: String::new(),
        },
        choice(
            "face",
            "Циферблат",
            &[("analog", "Стрелки"), ("digital", "Цифры")],
        ),
    ];
    m
}

/// CPU, memory and GPU load. Polls (Windows has no event for load), and only
/// while a Dock is on screen.
pub fn system_monitor() -> WidgetManifest {
    let mut m = manifest(
        "arc.system-monitor",
        "Монитор системы",
        "Загрузка процессора, памяти и видеокарты.",
        "gauge",
    );
    m.default_size = WidgetSize::M;
    m.permissions = vec!["system.metrics".into()];
    m.provider = Some(WidgetProviderId::SystemMetrics);
    m.settings = vec![choice(
        "style",
        "Вид",
        &[("rings", "Кольца"), ("bars", "Полосы")],
    )];
    m
}

/// What is playing, with play/pause and track buttons. Event-driven
/// (Windows media sessions); while nothing plays it shows a quiet tile or
/// hides, as the user chose.
pub fn media() -> WidgetManifest {
    let mut m = manifest(
        "arc.media",
        "Музыка",
        "Что играет сейчас, пауза и переключение треков.",
        "music",
    );
    m.default_size = WidgetSize::M;
    m.permissions = vec!["media.read".into(), "media.control".into()];
    m.provider = Some(WidgetProviderId::Media);
    m.update.when_hidden = WhenHidden::Continue;
    m.settings = vec![choice(
        "whenIdle",
        "Когда ничего не играет",
        &[("show", "Показывать"), ("hide", "Скрывать")],
    )];
    m
}

pub fn all() -> Vec<WidgetManifest> {
    vec![clock(), system_monitor(), media()]
}
