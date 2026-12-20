//! Event bus messages (13) and user commands.
//!
//! * [`GameEvent`] — facts emitted by the simulation ("what happened").
//! * [`GameCommand`] — requests from the UI / platform ("what to do").
//!
//! Both are Bevy ECS `Message`s (bevy_ecs 0.20). The engine drains command messages at the start
//! of every fixed step and drains event messages into [`EventLogEntry`] records at the end of the
//! step, so every event is logged exactly once and can be persisted as history.

use crate::environment::{EnvironmentEventRecord, WindowPoseMode};
use crate::personality::{Emotion, RelationshipLevel};
use crate::state::{CharacterState, InteractionKind, IrritationLevel, SpeechTone};
use bevy_ecs::message::Message;
use bevy_ecs::prelude::Resource;
use serde::{Deserialize, Serialize};

/// Human readable Russian label for an interaction kind.
pub fn interaction_label_ru(kind: InteractionKind) -> &'static str {
    match kind {
        InteractionKind::Talk => "Разговор",
        InteractionKind::Pet => "Погладить",
        InteractionKind::Feed => "Покормить",
        InteractionKind::GiveDrink => "Дать напиток",
        InteractionKind::Drag => "Перемещение",
        InteractionKind::BreakOffer => "Предложение перерыва",
    }
}

/// Facts emitted by the game simulation.
#[derive(Message, Clone, Debug, PartialEq)]
pub enum GameEvent {
    CharacterSpawned {
        instance_id: String,
        pack_id: String,
        name: String,
    },
    CharacterRemoved {
        instance_id: String,
        name: String,
    },
    /// Character finished walking / was relocated by the simulation.
    CharacterMoved {
        instance_id: String,
        x: f32,
        y: f32,
    },
    /// Character was explicitly relocated by the user ("Переместить").
    CharacterTeleported {
        instance_id: String,
        x: f32,
        y: f32,
    },
    CharacterStateChanged {
        instance_id: String,
        from: CharacterState,
        to: CharacterState,
    },
    CharacterInteracted {
        instance_id: String,
        kind: InteractionKind,
        detail: Option<String>,
    },
    /// Character entered the Angry state or changed irritation level.
    CharacterAngry {
        instance_id: String,
        level: IrritationLevel,
    },
    IrritationLevelChanged {
        instance_id: String,
        from: IrritationLevel,
        to: IrritationLevel,
    },
    NeedThreshold {
        instance_id: String,
        need: String,
        event: String,
        value: f32,
    },
    WorkDesireRolled {
        instance_id: String,
        wants: bool,
        desire: f32,
    },
    RefusedWork {
        instance_id: String,
    },
    WorkCompleted {
        instance_id: String,
    },
    BegIgnored {
        instance_id: String,
    },
    DrinkConsumed {
        instance_id: String,
        drink: String,
        alcoholic: bool,
        total_drinks: u32,
    },
    DrinkInterrupted {
        instance_id: String,
        drink: String,
        reason: String,
    },
    ItemCreated {
        item_id: String,
        def_id: String,
        source: String,
    },
    ItemPickedUp {
        item_id: String,
        def_id: String,
        by: String,
    },
    ItemConsumed {
        item_id: String,
        def_id: String,
        by: String,
    },
    ItemRemoved {
        item_id: String,
        def_id: String,
        reason: String,
    },
    ItemTrashed {
        item_id: String,
        def_id: String,
    },
    TimerStarted {
        id: String,
        label: String,
        duration_secs: f32,
    },
    TimerFinished {
        id: String,
        label: String,
    },
    TimerCancelled {
        id: String,
        label: String,
    },
    BreakOffered {
        instance_id: String,
        timer_label: Option<String>,
        phrase: String,
    },
    BreakOfferEnded {
        instance_id: String,
        accepted: bool,
    },
    PrankPerformed {
        instance_id: String,
        prank: String,
        details: String,
    },
    VirtualIconsSpawned {
        instance_id: String,
        count: u32,
    },
    /// Optional audio cue (a name from the active pack's `sounds` map).
    Sound {
        cue: String,
    },

    // --- Personality & Memory System events ---------------------------------------------------
    /// The user directly interacted with the character (talk, feed, pet, give, drag).
    UserInteracted {
        instance_id: String,
        kind: InteractionKind,
        detail: Option<String>,
    },
    UserGaveItem {
        instance_id: String,
        item_def: String,
        item_name: String,
    },
    UserPetCharacter {
        instance_id: String,
    },
    /// The user rejected / ignored a character request (drink, attention, break).
    UserRejectedRequest {
        instance_id: String,
        request: String,
    },
    CharacterRequestedAttention {
        instance_id: String,
        initiative: String,
    },
    SocialEventTriggered {
        instance_id: String,
        initiative: String,
        detail: String,
    },
    MoodChanged {
        instance_id: String,
        from: Emotion,
        to: Emotion,
    },
    RelationshipChanged {
        instance_id: String,
        from: RelationshipLevel,
        to: RelationshipLevel,
        friendship: f32,
    },
    MemoryCreated {
        instance_id: String,
        memory_type: String,
        summary: String,
        importance: f32,
    },
    HabitFormed {
        instance_id: String,
        habit: String,
        label: String,
    },
    HabitChanged {
        instance_id: String,
        habit: String,
        strength: f32,
    },
    PersonalityChanged {
        instance_id: String,
        trait_name: String,
        old: f32,
        new: f32,
    },

    /// Normalized Windows environment event with timestamp and significance.
    EnvironmentEvent(EnvironmentEventRecord),
}

impl GameEvent {
    /// Stable machine-readable event kind used by the history / event log.
    pub fn kind(&self) -> &'static str {
        match self {
            GameEvent::CharacterSpawned { .. } => "character_spawned",
            GameEvent::CharacterRemoved { .. } => "character_removed",
            GameEvent::CharacterMoved { .. } => "character_moved",
            GameEvent::CharacterTeleported { .. } => "character_teleported",
            GameEvent::CharacterStateChanged { .. } => "character_state_changed",
            GameEvent::CharacterInteracted { .. } => "character_interacted",
            GameEvent::CharacterAngry { .. } => "character_angry",
            GameEvent::IrritationLevelChanged { .. } => "irritation_level_changed",
            GameEvent::NeedThreshold { .. } => "need_threshold",
            GameEvent::WorkDesireRolled { .. } => "work_desire_rolled",
            GameEvent::RefusedWork { .. } => "refused_work",
            GameEvent::WorkCompleted { .. } => "work_completed",
            GameEvent::BegIgnored { .. } => "beg_ignored",
            GameEvent::DrinkConsumed { .. } => "drink_consumed",
            GameEvent::DrinkInterrupted { .. } => "drink_interrupted",
            GameEvent::ItemCreated { .. } => "item_created",
            GameEvent::ItemPickedUp { .. } => "item_picked_up",
            GameEvent::ItemConsumed { .. } => "item_consumed",
            GameEvent::ItemRemoved { .. } => "item_removed",
            GameEvent::ItemTrashed { .. } => "item_trashed",
            GameEvent::TimerStarted { .. } => "timer_started",
            GameEvent::TimerFinished { .. } => "timer_finished",
            GameEvent::TimerCancelled { .. } => "timer_cancelled",
            GameEvent::BreakOffered { .. } => "break_offered",
            GameEvent::BreakOfferEnded { .. } => "break_offer_ended",
            GameEvent::PrankPerformed { .. } => "prank_performed",
            GameEvent::VirtualIconsSpawned { .. } => "virtual_icons_spawned",
            GameEvent::Sound { .. } => "sound",
            GameEvent::UserInteracted { .. } => "user_interacted",
            GameEvent::UserGaveItem { .. } => "user_gave_item",
            GameEvent::UserPetCharacter { .. } => "user_pet_character",
            GameEvent::UserRejectedRequest { .. } => "user_rejected_request",
            GameEvent::CharacterRequestedAttention { .. } => "character_requested_attention",
            GameEvent::SocialEventTriggered { .. } => "social_event_triggered",
            GameEvent::MoodChanged { .. } => "mood_changed",
            GameEvent::RelationshipChanged { .. } => "relationship_changed",
            GameEvent::MemoryCreated { .. } => "memory_created",
            GameEvent::HabitFormed { .. } => "habit_formed",
            GameEvent::HabitChanged { .. } => "habit_changed",
            GameEvent::PersonalityChanged { .. } => "personality_changed",
            GameEvent::EnvironmentEvent(record) => record.event.kind(),
        }
    }

    /// Character instance this event is about, when applicable.
    pub fn character(&self) -> Option<&str> {
        match self {
            GameEvent::CharacterSpawned { instance_id, .. }
            | GameEvent::CharacterRemoved { instance_id, .. }
            | GameEvent::CharacterMoved { instance_id, .. }
            | GameEvent::CharacterTeleported { instance_id, .. }
            | GameEvent::CharacterStateChanged { instance_id, .. }
            | GameEvent::CharacterInteracted { instance_id, .. }
            | GameEvent::CharacterAngry { instance_id, .. }
            | GameEvent::IrritationLevelChanged { instance_id, .. }
            | GameEvent::NeedThreshold { instance_id, .. }
            | GameEvent::WorkDesireRolled { instance_id, .. }
            | GameEvent::RefusedWork { instance_id }
            | GameEvent::WorkCompleted { instance_id }
            | GameEvent::BegIgnored { instance_id }
            | GameEvent::DrinkConsumed { instance_id, .. }
            | GameEvent::DrinkInterrupted { instance_id, .. }
            | GameEvent::BreakOffered { instance_id, .. }
            | GameEvent::BreakOfferEnded { instance_id, .. }
            | GameEvent::PrankPerformed { instance_id, .. }
            | GameEvent::VirtualIconsSpawned { instance_id, .. }
            | GameEvent::UserInteracted { instance_id, .. }
            | GameEvent::UserGaveItem { instance_id, .. }
            | GameEvent::UserPetCharacter { instance_id }
            | GameEvent::UserRejectedRequest { instance_id, .. }
            | GameEvent::CharacterRequestedAttention { instance_id, .. }
            | GameEvent::SocialEventTriggered { instance_id, .. }
            | GameEvent::MoodChanged { instance_id, .. }
            | GameEvent::RelationshipChanged { instance_id, .. }
            | GameEvent::MemoryCreated { instance_id, .. }
            | GameEvent::HabitFormed { instance_id, .. }
            | GameEvent::HabitChanged { instance_id, .. }
            | GameEvent::PersonalityChanged { instance_id, .. } => Some(instance_id.as_str()),
            GameEvent::ItemPickedUp { by, .. } | GameEvent::ItemConsumed { by, .. } => {
                Some(by.as_str())
            }
            _ => None,
        }
    }

    /// Human readable Russian description for the event history.
    pub fn message_ru(&self) -> String {
        match self {
            GameEvent::CharacterSpawned { name, .. } => {
                format!("{name} появился на рабочем столе")
            }
            GameEvent::CharacterRemoved { name, .. } => {
                format!("{name} убран с рабочего стола")
            }
            GameEvent::CharacterMoved { instance_id, x, y } => {
                format!("{instance_id} остановился в точке ({x:.0}; {y:.0})")
            }
            GameEvent::CharacterTeleported { instance_id, x, y } => {
                format!("{instance_id} перенесён в точку ({x:.0}; {y:.0})")
            }
            GameEvent::CharacterStateChanged {
                instance_id,
                from,
                to,
            } => format!(
                "{instance_id}: {} → {}",
                from.label_ru(),
                to.label_ru()
            ),
            GameEvent::CharacterInteracted {
                instance_id,
                kind,
                detail,
            } => match detail {
                Some(detail) => format!(
                    "{instance_id}: {} ({detail})",
                    interaction_label_ru(*kind)
                ),
                None => format!("{instance_id}: {}", interaction_label_ru(*kind)),
            },
            GameEvent::CharacterAngry {
                instance_id,
                level,
            } => format!("{instance_id} злится: {}", level.label_ru()),
            GameEvent::IrritationLevelChanged {
                instance_id,
                from,
                to,
            } => format!(
                "{instance_id}: раздражение — {} → {}",
                from.label_ru(),
                to.label_ru()
            ),
            GameEvent::NeedThreshold {
                instance_id,
                need,
                event,
                value,
            } => format!("{instance_id}: порог «{event}» ({need} = {value:.0})"),
            GameEvent::WorkDesireRolled {
                instance_id,
                wants,
                desire,
            } => format!(
                "{instance_id}: желание работать {desire:.0} ({})",
                if *wants { "хочет" } else { "не хочет" }
            ),
            GameEvent::RefusedWork { instance_id } => {
                format!("{instance_id} отказался работать")
            }
            GameEvent::WorkCompleted { instance_id } => {
                format!("{instance_id} закончил работу")
            }
            GameEvent::BegIgnored { instance_id } => {
                format!("{instance_id}: клянчил, но остался без напитка")
            }
            GameEvent::DrinkConsumed {
                instance_id,
                drink,
                alcoholic,
                total_drinks,
            } => {
                if *alcoholic {
                    format!(
                        "{instance_id} выпил {drink} (всего алкоголя: {total_drinks})"
                    )
                } else {
                    format!("{instance_id} выпил {drink}")
                }
            }
            GameEvent::DrinkInterrupted {
                instance_id,
                drink,
                reason,
            } => format!("{instance_id}: питьё {drink} прервано ({reason})"),
            GameEvent::ItemCreated {
                def_id, source, ..
            } => format!("Появился предмет «{def_id}» ({source})"),
            GameEvent::ItemPickedUp { def_id, by, .. } => {
                format!("{by} поднял предмет «{def_id}»")
            }
            GameEvent::ItemConsumed { def_id, by, .. } => {
                format!("{by} выпил/съел «{def_id}»")
            }
            GameEvent::ItemRemoved {
                def_id, reason, ..
            } => format!("Предмет «{def_id}» удалён ({reason})"),
            GameEvent::ItemTrashed { def_id, .. } => {
                format!("Предмет «{def_id}» выброшен в корзину")
            }
            GameEvent::TimerStarted {
                label,
                duration_secs,
                ..
            } => format!(
                "Таймер «{label}» запущен ({})",
                format_duration(*duration_secs)
            ),
            GameEvent::TimerFinished { label, .. } => {
                format!("Таймер «{label}» завершён")
            }
            GameEvent::TimerCancelled { label, .. } => {
                format!("Таймер «{label}» отменён")
            }
            GameEvent::BreakOffered {
                instance_id,
                phrase,
                ..
            } => format!("{instance_id} предлагает перерыв: «{phrase}»"),
            GameEvent::BreakOfferEnded {
                instance_id,
                accepted,
            } => format!(
                "{instance_id}: предложение перерыва {}",
                if *accepted {
                    "принято"
                } else {
                    "завершено без ответа"
                }
            ),
            GameEvent::PrankPerformed {
                instance_id,
                prank,
                details,
            } => format!("{instance_id} устроил шалость «{prank}» ({details})"),
            GameEvent::VirtualIconsSpawned {
                instance_id, count, ..
            } => format!(
                "{instance_id}: временных значков на оверлее — {count} (только виртуальные)"
            ),
            GameEvent::Sound { cue } => format!("Звук: {cue}"),
            GameEvent::EnvironmentEvent(record) => record.event.message_ru(),
            GameEvent::UserInteracted {
                instance_id,
                kind,
                detail,
            } => match detail {
                Some(detail) => format!(
                    "{instance_id}: пользователь — {} ({detail})",
                    interaction_label_ru(*kind)
                ),
                None => format!(
                    "{instance_id}: пользователь — {}",
                    interaction_label_ru(*kind)
                ),
            },
            GameEvent::UserGaveItem {
                instance_id,
                item_name,
                ..
            } => format!("{instance_id} получил предмет «{item_name}»"),
            GameEvent::UserPetCharacter { instance_id } => {
                format!("{instance_id} погладили")
            }
            GameEvent::UserRejectedRequest {
                instance_id,
                request,
            } => format!("{instance_id}: пользователь отказал ({request})"),
            GameEvent::CharacterRequestedAttention {
                instance_id,
                initiative,
            } => format!("{instance_id} просит внимания ({initiative})"),
            GameEvent::SocialEventTriggered {
                instance_id,
                initiative,
                detail,
            } => {
                if detail.is_empty() {
                    format!("{instance_id}: социальная инициатива «{initiative}»")
                } else {
                    format!("{instance_id}: социальная инициатива «{initiative}» — {detail}")
                }
            }
            GameEvent::MoodChanged {
                instance_id,
                from,
                to,
            } => format!(
                "{instance_id}: настроение — {} → {}",
                from.label_ru(),
                to.label_ru()
            ),
            GameEvent::RelationshipChanged {
                instance_id,
                from,
                to,
                friendship,
            } => format!(
                "{instance_id}: отношения — {} → {} (дружба {friendship:.0})",
                from.label_ru(),
                to.label_ru()
            ),
            GameEvent::MemoryCreated {
                instance_id,
                memory_type,
                summary,
                importance,
            } => format!(
                "{instance_id}: воспоминание [{memory_type}] {summary} (важность {importance:.0})"
            ),
            GameEvent::HabitFormed {
                instance_id,
                label,
                ..
            } => format!("{instance_id}: сформировалась привычка «{label}»"),
            GameEvent::HabitChanged {
                instance_id,
                habit,
                strength,
            } => format!("{instance_id}: привычка {habit} изменилась (сила {strength:.0})"),
            GameEvent::PersonalityChanged {
                instance_id,
                trait_name,
                old,
                new,
            } => format!(
                "{instance_id}: черта {trait_name} изменилась ({old:.1} → {new:.1})"
            ),
        }
    }

    /// Machine-readable payload (JSON) persisted with the history entry.
    pub fn to_json(&self) -> String {
        let value = match self {
            GameEvent::CharacterSpawned {
                instance_id,
                pack_id,
                name,
            } => serde_json::json!({ "instance_id": instance_id, "pack_id": pack_id, "name": name }),
            GameEvent::CharacterRemoved {
                instance_id,
                name,
            } => serde_json::json!({ "instance_id": instance_id, "name": name }),
            GameEvent::CharacterMoved { instance_id, x, y } => {
                serde_json::json!({ "instance_id": instance_id, "x": x, "y": y })
            }
            GameEvent::CharacterTeleported { instance_id, x, y } => {
                serde_json::json!({ "instance_id": instance_id, "x": x, "y": y })
            }
            GameEvent::CharacterStateChanged {
                instance_id,
                from,
                to,
            } => serde_json::json!({ "instance_id": instance_id, "from": from, "to": to }),
            GameEvent::CharacterInteracted {
                instance_id,
                kind,
                detail,
            } => serde_json::json!({ "instance_id": instance_id, "kind": kind, "detail": detail }),
            GameEvent::CharacterAngry {
                instance_id,
                level,
            } => serde_json::json!({ "instance_id": instance_id, "level": level }),
            GameEvent::IrritationLevelChanged {
                instance_id,
                from,
                to,
            } => serde_json::json!({ "instance_id": instance_id, "from": from, "to": to }),
            GameEvent::NeedThreshold {
                instance_id,
                need,
                event,
                value,
            } => serde_json::json!({ "instance_id": instance_id, "need": need, "event": event, "value": value }),
            GameEvent::WorkDesireRolled {
                instance_id,
                wants,
                desire,
            } => serde_json::json!({ "instance_id": instance_id, "wants": wants, "desire": desire }),
            GameEvent::RefusedWork { instance_id } => {
                serde_json::json!({ "instance_id": instance_id })
            }
            GameEvent::WorkCompleted { instance_id } => {
                serde_json::json!({ "instance_id": instance_id })
            }
            GameEvent::BegIgnored { instance_id } => {
                serde_json::json!({ "instance_id": instance_id })
            }
            GameEvent::DrinkConsumed {
                instance_id,
                drink,
                alcoholic,
                total_drinks,
            } => serde_json::json!({ "instance_id": instance_id, "drink": drink, "alcoholic": alcoholic, "total_drinks": total_drinks }),
            GameEvent::DrinkInterrupted {
                instance_id,
                drink,
                reason,
            } => serde_json::json!({ "instance_id": instance_id, "drink": drink, "reason": reason }),
            GameEvent::ItemCreated {
                item_id,
                def_id,
                source,
            } => serde_json::json!({ "item_id": item_id, "def_id": def_id, "source": source }),
            GameEvent::ItemPickedUp { item_id, def_id, by } => {
                serde_json::json!({ "item_id": item_id, "def_id": def_id, "by": by })
            }
            GameEvent::ItemConsumed { item_id, def_id, by } => {
                serde_json::json!({ "item_id": item_id, "def_id": def_id, "by": by })
            }
            GameEvent::ItemRemoved {
                item_id,
                def_id,
                reason,
            } => serde_json::json!({ "item_id": item_id, "def_id": def_id, "reason": reason }),
            GameEvent::ItemTrashed { item_id, def_id } => {
                serde_json::json!({ "item_id": item_id, "def_id": def_id })
            }
            GameEvent::TimerStarted {
                id,
                label,
                duration_secs,
            } => serde_json::json!({ "id": id, "label": label, "duration_secs": duration_secs }),
            GameEvent::TimerFinished { id, label } => {
                serde_json::json!({ "id": id, "label": label })
            }
            GameEvent::TimerCancelled { id, label } => {
                serde_json::json!({ "id": id, "label": label })
            }
            GameEvent::BreakOffered {
                instance_id,
                timer_label,
                phrase,
            } => serde_json::json!({ "instance_id": instance_id, "timer_label": timer_label, "phrase": phrase }),
            GameEvent::BreakOfferEnded {
                instance_id,
                accepted,
            } => serde_json::json!({ "instance_id": instance_id, "accepted": accepted }),
            GameEvent::PrankPerformed {
                instance_id,
                prank,
                details,
            } => serde_json::json!({ "instance_id": instance_id, "prank": prank, "details": details }),
            GameEvent::VirtualIconsSpawned {
                instance_id,
                count,
            } => serde_json::json!({ "instance_id": instance_id, "count": count }),
            GameEvent::Sound { cue } => serde_json::json!({ "cue": cue }),
            GameEvent::EnvironmentEvent(record) => serde_json::json!(record),
            GameEvent::UserInteracted {
                instance_id,
                kind,
                detail,
            } => serde_json::json!({ "instance_id": instance_id, "kind": kind, "detail": detail }),
            GameEvent::UserGaveItem {
                instance_id,
                item_def,
                item_name,
            } => serde_json::json!({ "instance_id": instance_id, "item_def": item_def, "item_name": item_name }),
            GameEvent::UserPetCharacter { instance_id } => {
                serde_json::json!({ "instance_id": instance_id })
            }
            GameEvent::UserRejectedRequest {
                instance_id,
                request,
            } => serde_json::json!({ "instance_id": instance_id, "request": request }),
            GameEvent::CharacterRequestedAttention {
                instance_id,
                initiative,
            } => serde_json::json!({ "instance_id": instance_id, "initiative": initiative }),
            GameEvent::SocialEventTriggered {
                instance_id,
                initiative,
                detail,
            } => serde_json::json!({ "instance_id": instance_id, "initiative": initiative, "detail": detail }),
            GameEvent::MoodChanged {
                instance_id,
                from,
                to,
            } => serde_json::json!({ "instance_id": instance_id, "from": from, "to": to }),
            GameEvent::RelationshipChanged {
                instance_id,
                from,
                to,
                friendship,
            } => serde_json::json!({ "instance_id": instance_id, "from": from, "to": to, "friendship": friendship }),
            GameEvent::MemoryCreated {
                instance_id,
                memory_type,
                summary,
                importance,
            } => serde_json::json!({ "instance_id": instance_id, "memory_type": memory_type, "summary": summary, "importance": importance }),
            GameEvent::HabitFormed {
                instance_id,
                habit,
                label,
            } => serde_json::json!({ "instance_id": instance_id, "habit": habit, "label": label }),
            GameEvent::HabitChanged {
                instance_id,
                habit,
                strength,
            } => serde_json::json!({ "instance_id": instance_id, "habit": habit, "strength": strength }),
            GameEvent::PersonalityChanged {
                instance_id,
                trait_name,
                old,
                new,
            } => serde_json::json!({ "instance_id": instance_id, "trait_name": trait_name, "old": old, "new": new }),
        };
        value.to_string()
    }
}

/// Formats a duration in seconds as `1 ч 05 мин` / `5 мин` / `30 с`.
pub fn format_duration(secs: f32) -> String {
    let total = secs.max(0.0).round() as u64;
    if total >= 3600 {
        format!("{} ч {:02} мин", total / 3600, (total % 3600) / 60)
    } else if total >= 60 {
        format!("{} мин", total / 60)
    } else {
        format!("{total} с")
    }
}

/// Requests from the UI / platform to the simulation.
#[derive(Message, Clone, Debug, PartialEq)]
pub enum GameCommand {
    /// Spawn a character from a registered pack. `x = None` lets the engine pick a spot.
    SpawnCharacter {
        pack_id: String,
        x: Option<f32>,
    },
    RemoveCharacter {
        instance_id: String,
    },
    /// Queue a drink for a character. `item_def` must be a registered giveable consumable item.
    GiveDrink {
        instance_id: String,
        item_def: String,
    },
    Talk {
        instance_id: String,
    },
    Pet {
        instance_id: String,
    },
    Feed {
        instance_id: String,
    },
    /// Relocate a character to a horizontal position (context menu "Переместить").
    MoveCharacter {
        instance_id: String,
        x: f32,
    },
    StartTimer {
        label: String,
        duration_secs: f32,
    },
    CancelTimer {
        id: String,
    },
    AcceptBreakOffer {
        instance_id: String,
    },
    /// Internal/testing helper: force an immediate auto break-offer timer expiry.
    TriggerAutoOffer {
        instance_id: String,
    },
    /// Explicitly reject a pending request of the character (tests / external integrations;
    /// ignoring a begging episode or break offer also counts as a rejection).
    RejectRequest {
        instance_id: String,
        request: String,
    },
    /// Reset the character's personal history (memory, habits, relationship, mood, personality
    /// drift) to the pack defaults. Only issued by an explicit user action.
    ResetCharacterHistory {
        instance_id: String,
    },
    /// Request a visual window interaction (perch/observe/stand near) for a character.
    /// `mode = None` picks a mode from personality/geometry. Purely overlay-side.
    WindowInteraction {
        instance_id: String,
        mode: Option<WindowPoseMode>,
    },
}

/// One record in the event log / persisted history.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EventLogEntry {
    /// Monotonic sequence number inside the running session (starts at 1).
    pub seq: u64,
    /// World time in seconds.
    pub time: f64,
    pub kind: String,
    pub character: Option<String>,
    pub message: String,
    pub data_json: String,
}

/// In-memory event log resource (bounded ring buffer).
#[derive(Resource, Clone, Debug, Default)]
pub struct EventLog {
    pub entries: Vec<EventLogEntry>,
    next_seq: u64,
    pub capacity: usize,
}

impl EventLog {
    pub fn new(capacity: usize) -> Self {
        Self {
            entries: Vec::new(),
            next_seq: 1,
            capacity: capacity.max(1),
        }
    }

    pub fn push(&mut self, time: f64, event: &GameEvent) -> u64 {
        let seq = self.next_seq;
        self.next_seq += 1;
        self.entries.push(EventLogEntry {
            seq,
            time,
            kind: event.kind().to_string(),
            character: event.character().map(str::to_owned),
            message: event.message_ru(),
            data_json: event.to_json(),
        });
        if self.entries.len() > self.capacity {
            let overflow = self.entries.len() - self.capacity;
            self.entries.drain(..overflow);
        }
        seq
    }

    pub fn last_seq(&self) -> u64 {
        self.next_seq.saturating_sub(1)
    }

    /// Entries with `seq > after_seq` (used by the app to stream new events to storage / audio).
    pub fn since(&self, after_seq: u64) -> impl Iterator<Item = &EventLogEntry> {
        let first = self
            .entries
            .first()
            .map(|e| e.seq)
            .unwrap_or(self.next_seq);
        let skip = after_seq.saturating_sub(first - 1) as usize;
        self.entries.iter().skip(skip).filter(move |e| e.seq > after_seq)
    }

    pub fn last_entry(&self) -> Option<&EventLogEntry> {
        self.entries.last()
    }
}

/// Tone for generic speech bubbles (re-exported for convenience).
pub fn tone_label_ru(tone: SpeechTone) -> &'static str {
    match tone {
        SpeechTone::Normal => "обычный",
        SpeechTone::Happy => "радостный",
        SpeechTone::Angry => "злой",
        SpeechTone::Begging => "просящий",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_event_kind_and_message_is_defined() {
        let events = [
            GameEvent::CharacterSpawned {
                instance_id: "kent-1".into(),
                pack_id: "drunk-kent".into(),
                name: "Кент".into(),
            },
            GameEvent::TimerFinished {
                id: "t1".into(),
                label: "Отчёт".into(),
            },
            GameEvent::DrinkConsumed {
                instance_id: "kent-1".into(),
                drink: "Пиво".into(),
                alcoholic: true,
                total_drinks: 3,
            },
            GameEvent::Sound { cue: "gulp".into() },
            GameEvent::UserInteracted {
                instance_id: "kent-1".into(),
                kind: InteractionKind::Talk,
                detail: None,
            },
            GameEvent::UserGaveItem {
                instance_id: "kent-1".into(),
                item_def: "beer".into(),
                item_name: "Пиво".into(),
            },
            GameEvent::UserPetCharacter { instance_id: "kent-1".into() },
            GameEvent::UserRejectedRequest {
                instance_id: "kent-1".into(),
                request: "drink".into(),
            },
            GameEvent::CharacterRequestedAttention {
                instance_id: "kent-1".into(),
                initiative: "request_attention".into(),
            },
            GameEvent::SocialEventTriggered {
                instance_id: "kent-1".into(),
                initiative: "greeting".into(),
                detail: "Привет".into(),
            },
            GameEvent::MoodChanged {
                instance_id: "kent-1".into(),
                from: Emotion::Neutral,
                to: Emotion::Happy,
            },
            GameEvent::RelationshipChanged {
                instance_id: "kent-1".into(),
                from: RelationshipLevel::Stranger,
                to: RelationshipLevel::Friend,
                friendship: 42.0,
            },
            GameEvent::MemoryCreated {
                instance_id: "kent-1".into(),
                memory_type: "gift".into(),
                summary: "Пользователь дал напиток".into(),
                importance: 42.0,
            },
            GameEvent::HabitFormed {
                instance_id: "kent-1".into(),
                habit: "drink_preference:beer".into(),
                label: "Любимый напиток: Пиво".into(),
            },
            GameEvent::HabitChanged {
                instance_id: "kent-1".into(),
                habit: "drink_preference:beer".into(),
                strength: 80.0,
            },
            GameEvent::PersonalityChanged {
                instance_id: "kent-1".into(),
                trait_name: "sociability".into(),
                old: 75.0,
                new: 75.1,
            },
        ];
        for event in &events {
            assert!(!event.kind().is_empty());
            assert!(!event.message_ru().is_empty());
            if matches!(event, GameEvent::Sound { .. } | GameEvent::TimerFinished { .. }) {
                assert_eq!(event.character(), None);
            } else {
                assert_eq!(event.character(), Some("kent-1"));
            }
            let json: serde_json::Value = serde_json::from_str(&event.to_json()).unwrap();
            assert!(json.is_object());
        }
    }

    #[test]
    fn event_log_since_and_ring_buffer() {
        let mut log = EventLog::new(3);
        for i in 0..5 {
            log.push(i as f64, &GameEvent::Sound { cue: format!("s{i}") });
        }
        assert_eq!(log.entries.len(), 3);
        assert_eq!(log.last_seq(), 5);
        let seqs: Vec<u64> = log.since(3).map(|e| e.seq).collect();
        assert_eq!(seqs, vec![4, 5]);
        assert_eq!(log.since(0).count(), 3);
        assert_eq!(log.since(5).count(), 0);
    }

    #[test]
    fn duration_formatting() {
        assert_eq!(format_duration(30.0), "30 с");
        assert_eq!(format_duration(300.0), "5 мин");
        assert_eq!(format_duration(3900.0), "1 ч 05 мин");
    }
}
