"""Generates the built-in «Кент-алкаш» character pack: sprites, UI icons, sounds and JSON configs.

Run from the repository root:  python tools/gen_assets.py
Outputs into characters/drunk-kent/.
"""

from __future__ import annotations

import json
import math
import os
import random
import struct
import sys
import wave

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import pixel_art as pa  # noqa: E402
import companion_art as ca  # noqa: E402

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
PACK = os.path.join(ROOT, "characters", "drunk-kent")


def ensure_dirs():
    for sub in ("sprites/kent", "sprites/items", "ui", "sounds", "config"):
        os.makedirs(os.path.join(PACK, sub), exist_ok=True)


# --- sounds ---------------------------------------------------------------------------------


def write_wav(path: str, samples: list[float], rate: int = 22050):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with wave.open(path, "wb") as w:
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(rate)
        frames = bytearray()
        for s in samples:
            v = max(-1.0, min(1.0, s))
            frames += struct.pack("<h", int(v * 30000))
        w.writeframes(bytes(frames))


def gen_sounds():
    rng = random.Random(42)
    rate = 22050

    def silence(dur):
        return [0.0] * int(dur * rate)

    # gulp: two quick descending "bloop" tones
    samples = []
    for f0, f1, dur in ((420.0, 190.0, 0.11), (360.0, 160.0, 0.13)):
        n = int(dur * rate)
        for i in range(n):
            t = i / rate
            f = f0 + (f1 - f0) * (i / n)
            env = math.sin(math.pi * i / n) ** 1.5
            samples.append(0.55 * env * math.sin(2 * math.pi * f * t))
        samples += silence(0.035)
    write_wav(os.path.join(PACK, "sounds", "gulp.wav"), samples, rate)

    # clink: bright glassy ping with two partials + short noise transient
    n = int(0.22 * rate)
    out = []
    for i in range(n):
        t = i / rate
        env = math.exp(-t * 26.0)
        s = 0.35 * env * math.sin(2 * math.pi * 2450 * t)
        s += 0.2 * env * math.sin(2 * math.pi * 3720 * t)
        s += 0.12 * math.exp(-t * 90.0) * (rng.random() * 2 - 1)
        out.append(s)
    write_wav(os.path.join(PACK, "sounds", "clink.wav"), out, rate)

    # trash: soft thump + paper crush noise
    n = int(0.26 * rate)
    out = []
    for i in range(n):
        t = i / rate
        env = math.exp(-t * 14.0)
        s = 0.45 * env * math.sin(2 * math.pi * (140 - 60 * t / 0.26) * t)
        s += 0.18 * math.exp(-t * 22.0) * (rng.random() * 2 - 1)
        out.append(s)
    write_wav(os.path.join(PACK, "sounds", "trash.wav"), out, rate)


# --- configs ----------------------------------------------------------------------------------


def items_config() -> dict:
    return {
        "schema_version": 1,
        "items": [
            {
                "id": "beer",
                "name": "Пиво",
                "category": "drink",
                "sprite": "sprites/items/beer.png",
                "size": [10, 22],
                "physics": {"restitution": 0.25, "friction": 500, "mass": 0.9},
                "consumable": {
                    "effects": [
                        {"need": "satiety", "amount": 5},
                        {"need": "hydration", "amount": 8},
                        {"need": "energy", "amount": 2},
                        {"need": "alcohol", "amount": 22},
                        {"need": "irritation", "amount": -7},
                    ],
                    "duration_secs": 2.6,
                    "animation": "drink_beer",
                    "waste_item": "empty_bottle_beer",
                    "waste_count": 1,
                    "is_alcoholic": True,
                    "thanks_phrase": "thanks_drink",
                    "sound": "gulp",
                },
                "tags": ["alcohol"],
            },
            {
                "id": "vodka",
                "name": "Водка",
                "category": "drink",
                "sprite": "sprites/items/vodka.png",
                "size": [10, 22],
                "physics": {"restitution": 0.22, "friction": 470, "mass": 1.0},
                "consumable": {
                    "effects": [
                        {"need": "satiety", "amount": 1},
                        {"need": "hydration", "amount": -5},
                        {"need": "energy", "amount": -3},
                        {"need": "alcohol", "amount": 42},
                        {"need": "irritation", "amount": -14},
                    ],
                    "duration_secs": 2.2,
                    "animation": "drink_vodka",
                    "waste_item": "empty_bottle_vodka",
                    "waste_count": 1,
                    "is_alcoholic": True,
                    "thanks_phrase": "thanks_vodka",
                    "sound": "gulp",
                },
                "tags": ["alcohol", "strong"],
            },
            {
                "id": "cola",
                "name": "Кола",
                "category": "drink",
                "sprite": "sprites/items/cola.png",
                "size": [10, 22],
                "physics": {"restitution": 0.35, "friction": 560, "mass": 0.6},
                "consumable": {
                    "effects": [
                        {"need": "satiety", "amount": 7},
                        {"need": "hydration", "amount": 26},
                        {"need": "energy", "amount": 16},
                        {"need": "alcohol", "amount": -5},
                        {"need": "irritation", "amount": -3},
                    ],
                    "duration_secs": 2.4,
                    "animation": "drink_cola",
                    "waste_item": "empty_bottle_cola",
                    "waste_count": 1,
                    "is_alcoholic": False,
                    "thanks_phrase": "thanks_soda",
                    "sound": "gulp",
                },
                "tags": ["soda"],
            },
            {
                "id": "water",
                "name": "Вода",
                "category": "drink",
                "sprite": "sprites/items/water.png",
                "size": [10, 22],
                "physics": {"restitution": 0.35, "friction": 560, "mass": 0.6},
                "consumable": {
                    "effects": [
                        {"need": "hydration", "amount": 42},
                        {"need": "energy", "amount": 3},
                        {"need": "alcohol", "amount": -8},
                        {"need": "irritation", "amount": -1},
                    ],
                    "duration_secs": 2.0,
                    "animation": "drink_water",
                    "waste_item": "empty_bottle_water",
                    "waste_count": 1,
                    "is_alcoholic": False,
                    "thanks_phrase": "thanks_water",
                    "sound": "gulp",
                },
                "tags": ["soft"],
            },
            {
                "id": "empty_bottle_beer",
                "name": "Пустая бутылка (пиво)",
                "category": "trash",
                "sprite": "sprites/items/empty_bottle_beer.png",
                "size": [10, 22],
                "physics": {"restitution": 0.34, "friction": 460, "mass": 0.8},
                "giveable": False,
                "trashable": True,
                "tags": ["bottle", "glass"],
            },
            {
                "id": "empty_bottle_vodka",
                "name": "Пустая бутылка (водка)",
                "category": "trash",
                "sprite": "sprites/items/empty_bottle_vodka.png",
                "size": [10, 22],
                "physics": {"restitution": 0.3, "friction": 440, "mass": 0.9},
                "giveable": False,
                "trashable": True,
                "tags": ["bottle", "glass"],
            },
            {
                "id": "empty_bottle_cola",
                "name": "Пустая бутылка (кола)",
                "category": "trash",
                "sprite": "sprites/items/empty_bottle_cola.png",
                "size": [10, 22],
                "physics": {"restitution": 0.4, "friction": 560, "mass": 0.5},
                "giveable": False,
                "trashable": True,
                "tags": ["bottle", "plastic"],
            },
            {
                "id": "empty_bottle_water",
                "name": "Пустая бутылка (вода)",
                "category": "trash",
                "sprite": "sprites/items/empty_bottle_water.png",
                "size": [10, 22],
                "physics": {"restitution": 0.4, "friction": 560, "mass": 0.5},
                "giveable": False,
                "trashable": True,
                "tags": ["bottle", "plastic"],
            },
            {
                "id": "crumpled_paper",
                "name": "Скомканная бумага",
                "category": "trash",
                "sprite": "sprites/items/crumpled_paper.png",
                "size": [12, 12],
                "physics": {"restitution": 0.18, "friction": 640, "mass": 0.2},
                "giveable": False,
                "trashable": True,
                "tags": ["paper"],
            },
        ],
    }


def manifest_config() -> dict:
    return {
        "id": "drunk-kent",
        "name": "Кент-алкаш",
        "version": "1.0.0",
        "author": "Desktop Kents",
        "description": "Добродушный кент в профиль: пепельно-каштановые взъерошенные волосы с чёлкой, лёгкие усы и щетина, чёрный свитер-гольф крупной вязки; любит пиво, не любит работать и обожает перерывчики.",
        "entry": None,
        "assets": ".",
        "api_version": "1.0",
        "permissions": [],
        "dependencies": [],
    }


def character_config(items: list[dict]) -> dict:
    # Спрайты Кента — 128×128 кадры из tools/companion_art.py (тот же образ, что в наборе
    # Assets/Characters/Companion): на экране спрайт занимает 44×44 мировых пикселя.
    fw = 128
    fh = 128

    def anim(name: str, frames: int, fps: float, looping: bool) -> dict:
        return {
            "sheet": f"sprites/kent/{name}.png",
            "frame_width": fw,
            "frame_height": fh,
            "frames": frames,
            "fps": fps,
            "looping": looping,
        }

    return {
        "id": "drunk-kent",
        "name": "Кент",
        "description": "Кент-алкаш — первый персонаж Desktop Kents. Пепельно-каштановые взъерошенные волосы с длинной чёлкой, спокойный чуть опущенный взгляд, лёгкие усы и щетина, чёрный свитер-гольф крупной вязки, тёмные брюки и тёмные кроссовки со светлой подошвой; на работе печатает на ноутбуке.",
        "sprite": {"width": 44, "height": 44, "shadow_width": 28},
        "animations": {
            "idle": anim("idle", 8, 4.0, True),
            "walk": anim("walk", 8, 10.0, True),
            "turn": anim("turn", 2, 8.0, False),
            "sit": anim("sit", 6, 2.5, True),
            "sleeping": anim("sleeping", 6, 2.2, True),
            "lying": anim("lying", 2, 1.6, True),
            "drink": anim("drink", 8, 4.0, False),
            "drink_beer": anim("drink_beer", 8, 4.0, False),
            "drink_vodka": anim("drink_vodka", 8, 4.0, False),
            "drink_cola": anim("drink_cola", 8, 4.0, False),
            "drink_water": anim("drink_water", 8, 4.0, False),
            "angry": anim("angry", 4, 7.0, True),
            "happy": anim("happy", 4, 6.0, True),
            "begging": anim("begging", 4, 4.5, True),
            "working": anim("working", 6, 3.6, True),
            "interacting": anim("interacting", 4, 5.0, True),
        },
        "state_animations": {
            "idle": "idle",
            "walking": "walk",
            "drinking": "drink",
            "sleeping": "sleeping",
            "angry": "angry",
            "begging": "begging",
            "playing": "happy",
            "working": "working",
            "interacting": "interacting",
            "resting": "sit",
        },
        "needs": [
            {
                "id": "satiety",
                "name": "Сытость",
                "initial": 70,
                "min": 0,
                "max": 100,
                "rate_per_minute": -0.9,
                "thresholds": [
                    {"value": 35, "direction": "below", "event": "hungry", "hysteresis": 6},
                    {"value": 12, "direction": "below", "event": "very_hungry", "hysteresis": 4},
                ],
            },
            {
                "id": "hydration",
                "name": "Жажда утолена",
                "initial": 65,
                "min": 0,
                "max": 100,
                "rate_per_minute": -1.1,
                "thresholds": [
                    {"value": 42, "direction": "below", "event": "thirsty", "hysteresis": 6},
                    {"value": 18, "direction": "below", "event": "very_thirsty", "hysteresis": 4},
                ],
            },
            {
                "id": "energy",
                "name": "Энергия",
                "initial": 75,
                "min": 0,
                "max": 100,
                "rate_per_minute": -0.65,
                "thresholds": [
                    {"value": 35, "direction": "below", "event": "tired", "hysteresis": 6},
                    {"value": 15, "direction": "below", "event": "exhausted", "hysteresis": 4},
                ],
            },
            {
                "id": "irritation",
                "name": "Раздражение",
                "initial": 10,
                "min": 0,
                "max": 100,
                "rate_per_minute": -0.2,
                "thresholds": [
                    {"value": 25, "direction": "above", "event": "displeased", "hysteresis": 5},
                    {"value": 50, "direction": "above", "event": "irritated", "hysteresis": 5},
                    {"value": 75, "direction": "above", "event": "very_irritated", "hysteresis": 5},
                    {"value": 5, "direction": "below", "event": "calm", "hysteresis": 5},
                ],
            },
            {
                "id": "work_desire",
                "name": "Желание работать",
                "initial": 10,
                "min": 0,
                "max": 100,
                "rate_per_minute": 0,
                "thresholds": [
                    {"value": 50, "direction": "above", "event": "wants_work", "hysteresis": 8},
                ],
            },
            {
                "id": "alcohol",
                "name": "Алкоголь в крови",
                "initial": 0,
                "min": 0,
                "max": 100,
                "rate_per_minute": -0.55,
                "thresholds": [
                    {"value": 25, "direction": "above", "event": "tipsy", "hysteresis": 6},
                    {"value": 60, "direction": "above", "event": "drunk", "hysteresis": 8},
                ],
            },
        ],
        "behavior": {
            "repeat_penalty": 0.3,
            "recent_memory": 3,
            "options": [
                {
                    "state": "idle",
                    "weight": 1.0,
                    "duration": [2.2, 4.5],
                },
                {
                    "state": "walking",
                    "weight": 1.25,
                    "cooldown_secs": 2.0,
                    "modifiers": [
                        {"need": "energy", "above": 40, "factor": 1.2},
                        {"need": "energy", "below": 20, "factor": 0.15},
                        {"need": "alcohol", "above": 25, "factor": 1.35},
                    ],
                },
                {
                    "state": "sleeping",
                    "weight": 0.5,
                    "conditions": [{"need": "energy", "max": 65}],
                    "modifiers": [
                        {"need": "energy", "below": 30, "factor": 6.0},
                        {"need": "energy", "below": 15, "factor": 2.0},
                        {"need": "irritation", "above": 50, "factor": 0.6},
                    ],
                    "cooldown_secs": 25.0,
                },
                {
                    "state": "resting",
                    "weight": 0.65,
                    "conditions": [{"need": "energy", "max": 92}],
                    "modifiers": [
                        {"need": "energy", "below": 50, "factor": 2.2},
                        {"need": "irritation", "above": 30, "factor": 1.7},
                    ],
                    "cooldown_secs": 7.0,
                },
                {
                    "state": "begging",
                    "weight": 0.7,
                    "modifiers": [
                        {"need": "hydration", "below": 55, "factor": 2.2},
                        {"need": "satiety", "below": 45, "factor": 1.8},
                        {"need": "alcohol", "above": 40, "factor": 1.5},
                        {"need": "irritation", "above": 40, "factor": 0.4},
                    ],
                    "cooldown_secs": 28.0,
                },
                {
                    "state": "playing",
                    "weight": 0.6,
                    "conditions": [
                        {"need": "energy", "min": 30},
                        {"need": "irritation", "max": 45},
                    ],
                    "modifiers": [
                        {"need": "alcohol", "above": 20, "factor": 2.0},
                        {"need": "work_desire", "above": 50, "factor": 0.2},
                    ],
                    "cooldown_secs": 16.0,
                },
                {
                    "state": "working",
                    "weight": 0.55,
                    "conditions": [
                        {"need": "work_desire", "min": 40},
                        {"need": "energy", "min": 25},
                        {"need": "irritation", "max": 65},
                    ],
                    "modifiers": [
                        {"need": "work_desire", "above": 60, "factor": 2.5},
                        {"need": "energy", "below": 35, "factor": 0.4},
                    ],
                    "cooldown_secs": 22.0,
                },
            ],
            "state_durations": {
                "idle": [2.2, 4.5],
                "walking": [3.0, 8.0],
                "sleeping": [18.0, 32.0],
                "resting": [4.0, 7.5],
                "begging": [4.0, 7.0],
                "playing": [3.0, 6.0],
                "working": [10.0, 18.0],
                "interacting": [1.6, 2.4],
                "angry": [5.0, 9.0],
            },
            "state_need_rates": {
                "sleeping": {"energy": 14.0, "irritation": -1.2, "satiety": -0.2, "alcohol": 0.25},
                "resting": {"energy": 4.5, "irritation": -2.2},
                "working": {"energy": -2.4, "work_desire": -2.2, "hydration": -0.6, "satiety": -0.4, "irritation": 0.7},
                "playing": {"energy": -1.2, "irritation": -1.4, "hydration": -0.5, "work_desire": -0.6},
                "walking": {"energy": -0.3, "hydration": -0.3},
                "begging": {"irritation": 0.4, "energy": -0.2},
                "angry": {"energy": -0.6, "irritation": 0.6},
            },
            "cooldowns": {
                "idle": 0.0,
                "walking": 2.0,
                "sleeping": 30.0,
                "resting": 8.0,
                "begging": 30.0,
                "playing": 20.0,
                "working": 25.0,
                "interacting": 0.0,
                "angry": 0.0,
            },
            "irritation_thresholds": [25.0, 50.0, 75.0],
            "anger_exit_threshold": 55.0,
            "neglect": {"enabled": True, "grace_secs": 75.0, "ramp_secs": 180.0, "irritation_per_min": 2.4},
            "work": {
                "roll_interval": [45.0, 100.0],
                "chance": 0.2,
                "want_range": [55.0, 92.0],
                "no_want_range": [0.0, 22.0],
                "refuse_energy_below": 25.0,
                "refuse_irritation_above": 60.0,
                "refuse_work_desire": 12.0,
                "completion_work_desire": 6.0,
                "duration": [10.0, 18.0],
            },
            "breaks": {
                "chance_rare": 0.45,
                "chance_normal": 0.8,
                "chance_often": 1.0,
                "cooldown_rare": 600.0,
                "cooldown_normal": 300.0,
                "cooldown_often": 150.0,
                "auto_interval_rare": 1500.0,
                "auto_interval_normal": 800.0,
                "auto_interval_often": 360.0,
                "offer_duration": 5.0,
                "walk_timeout": 14.0,
                "pending_timeout": 45.0,
            },
            "pranks": {
                "interval": [5.0, 9.0],
                "initial_delay": [2.0, 4.0],
                "lie_duration": [4.0, 8.0],
                "weights": {
                    "move_bottle": 3.0,
                    "lie_down": 2.0,
                    "bubble_storm": 2.5,
                    "fake_icons": 2.0,
                    "litter": 3.0,
                },
                "litter_items": ["crumpled_paper"],
                "bubble_texts": ["ЫЫЫ!", "Иди работай!", "Налей лучше!", "Скучно!", "Где мой стакан?!"],
                "icon_labels": ["Мои документы", "Корзина", "Отчёт.txt", "Не трогать!", "Секрет", "Новая папка"],
                "fake_icon_ttl": [6.0, 10.0],
                "max_fake_icons": 5,
            },
            "begging": {
                "ignored_irritation": 8.0,
                "fulfilled_irritation": 10.0,
                "hunger_threshold": 38.0,
                "hungry_phrase_chance": 0.6,
            },
            "drinking": {"give_offset": 130.0, "pickup_distance": 22.0, "max_fetch_distance": 12000.0},
            "movement": {
                "walk_speed": 85.0,
                "climb_speed": 260.0,
                "gravity": 2400.0,
                "alcohol_wobble": 0.35,
                "min_walk_distance": 120.0,
                "max_walk_distance": 520.0,
                "walk_timeout": 14.0,
                "arrival_epsilon": 2.0,
                "turn_anim_time": 0.25,
            },
            "feed_effect": [
                {"need": "satiety", "amount": 42},
                {"need": "hydration", "amount": 4},
                {"need": "irritation", "amount": -10},
            ],
            "talk_effect": [
                {"need": "irritation", "amount": -7},
                {"need": "work_desire", "amount": 3},
            ],
            "pet_effect": [
                {"need": "irritation", "amount": -13},
                {"need": "energy", "amount": 1},
            ],
            "give_while_angry_irritation": 14.0,
            "idle_mutter_interval": [18.0, 36.0],
            "phrase_cooldown": 32.0,
            "threshold_speech_cooldown": 50.0,
            "work_desire_initial": 10.0,
        },
        "personality": {'traits': {'sociability': 75.0,
                    'laziness': 85.0,
                    'mischievousness': 90.0,
                    'irritability': 65.0,
                    'curiosity': 55.0,
                    'affection': 70.0,
                    'confidence': 80.0,
                    'persistence': 40.0,
                    'playfulness': 90.0,
                    'independence': 60.0}},
        "mood": {'initial': {'happiness': 55.0,
                     'stress': 14.0,
                     'loneliness': 24.0,
                     'excitement': 48.0,
                     'confidence': 58.0,
                     'affection': 48.0},
         'baseline': {'happiness': 55.0,
                      'stress': 12.0,
                      'loneliness': 22.0,
                      'excitement': 45.0,
                      'confidence': 55.0,
                      'affection': 48.0},
         'recovery_per_min': 0.015,
         'stress_decay_per_min': 0.25,
         'excitement_decay_per_min': 0.2,
         'loneliness_per_min': 0.06,
         'max_active_effects': 3},
        "social": {'check_interval_secs': 5.0,
         'initial_delay_secs': 20.0,
         'min_gap_secs': 30.0,
         'max_per_hour': 8,
         'max_active': 8,
         'ui_suppress_grace_secs': 10.0,
         'max_route_factor': 1.35,
         'min_route_factor': 0.75,
         'initiatives': {'greeting': {'enabled': True, 'cooldown_secs': 200.0, 'chance': 0.7, 'priority': 1.0},
                         'request_attention': {'enabled': True,
                                               'cooldown_secs': 280.0,
                                               'chance': 0.65,
                                               'priority': 2.0,
                                               'min_friendship': 10.0},
                         'observation': {'enabled': True, 'cooldown_secs': 190.0, 'chance': 0.6, 'priority': 1.5},
                         'play': {'enabled': True,
                                  'cooldown_secs': 300.0,
                                  'chance': 0.6,
                                  'priority': 2.5,
                                  'min_friendship': 15.0}}},
        "memory": {'short_term_limit': 32,
         'long_term_limit': 100,
         'episodic_limit': 50,
         'importance_decay_per_hour': 1.6,
         'forget_threshold': 4.0,
         'aggregate_min_repetitions': 3,
         'episodic_importance_threshold': 55.0,
         'max_importance': 100.0},
        "habits": {'max_habits': 32,
         'formation_repetitions': 4,
         'strength_per_repetition': 25.0,
         'max_strength': 100.0,
         'decay_per_hour': 8.0,
         'forget_threshold': 5.0,
         'reinforce_strength': 20.0},
        "dialogue": {'anti_repeat_window': 4,
          'default_rule_cooldown_secs': 30.0,
          'rules': [{'id': 'talk_lonely',
                     'category': 'talk',
                     'mood': 'lonely',
                     'priority': 4.0,
                     'cooldown_secs': 40.0,
                     'lines': ['{user}, а ты вообще меня замечаешь? {name} тут, между прочим...',
                               'Посиди со мной, {user}. Вдвоём не так одиноко.']},
                    {'id': 'talk_friend',
                     'category': 'talk',
                     'mood': 'happy',
                     'relationship_min': 25.0,
                     'priority': 3.0,
                     'cooldown_secs': 45.0,
                     'lines': ['{name} рад тебя видеть, {user}! Как сам?',
                               'С тобой, {user}, даже работать не так лень.']},
                    {'id': 'talk_curious',
                     'category': 'talk',
                     'mood': 'curious',
                     'priority': 2.0,
                     'cooldown_secs': 40.0,
                     'lines': ['А что это у тебя там? {name} просто спрашивает из любопытства.']},
                    {'id': 'greeting_friend',
                     'category': 'greeting',
                     'relationship_min': 40.0,
                     'priority': 3.0,
                     'cooldown_secs': 60.0,
                     'lines': ['О, {user}! {name} на месте, настроение — {mood}!',
                               'Здорово, {user}! Давно не виделись.']},
                    {'id': 'pet_habit',
                     'category': 'pet',
                     'required_habit': 'interaction:pet',
                     'priority': 2.0,
                     'cooldown_secs': 30.0,
                     'lines': ['Мур-р... то есть, нормально всё, {user}! {name} привык.']},
                    {'id': 'begging_favorite',
                     'category': 'begging',
                     'required_habit': 'drink_preference:beer',
                     'priority': 4.0,
                     'cooldown_secs': 35.0,
                     'lines': ['{user}, ну где там мой любимый напиток — {favorite_drink}?',
                               '{name} ждёт {favorite_drink}, {user}!']},
                    {'id': 'thanks_favorite',
                     'category': 'thanks_drink',
                     'required_habit': 'beer',
                     'priority': 2.0,
                     'cooldown_secs': 20.0,
                     'lines': ['Вот это {drink_name} — то, что надо! Спасибо, {user}!']},
                    {'id': 'talk_remembers_gift',
                     'category': 'talk',
                     'required_memory': 'gift',
                     'priority': 3.5,
                     'cooldown_secs': 35.0,
                     'lines': ['{user}, спасибо за угощение! {name} помнит: {memory}',
                               '{user}, а {name} всё помнит про подарок: {memory}']},
                    {'id': 'initiative_greeting_friend',
                     'category': 'initiative_greeting',
                     'relationship_min': 30.0,
                     'priority': 2.0,
                     'cooldown_secs': 60.0,
                     'lines': ['{user}, привет! Это снова {name}, и он всё ещё хочет внимания.']},
                    {'id': 'initiative_request_lonely',
                     'category': 'initiative_request',
                     'mood': 'lonely',
                     'priority': 3.0,
                     'cooldown_secs': 60.0,
                     'lines': ['{user}, {name} скучает... посиди со мной немножко?',
                               'Эй, {user}, уделишь {name} минутку?']},
                    {'id': 'initiative_observation_note',
                     'category': 'initiative_observation',
                     'priority': 1.5,
                     'cooldown_secs': 45.0,
                     'lines': ['{name} наблюдает: сейчас {time_of_day}, настроение — {mood}.',
                               'Кстати, {user}, {name} помнит: {memory}']},
                    {'id': 'idle_night',
                     'category': 'idle_mutter',
                     'hour_min': 23.0,
                     'hour_max': 6.0,
                     'priority': 2.0,
                     'cooldown_secs': 60.0,
                     'lines': ['Ночь на дворе... {name} бы поспал, да настроение — {mood}.',
                               'Тихо-то как, {user}...']},
                    {'id': 'env_game_happy',
                     'category': 'env_gaming',
                     'mood': 'happy',
                     'priority': 2.5,
                     'cooldown_secs': 75.0,
                     'lines': ['Опа, игра! А это уже интересно.', 'Может, и мне попробовать, {user}?']},
                    {'id': 'env_dev_friend',
                     'category': 'env_development',
                     'relationship_min': 20.0,
                     'priority': 2.0,
                     'cooldown_secs': 80.0,
                     'lines': ['Ну что, коллега, работаем, {user}?',
                               'О, опять программируем? Надеюсь, без ошибок компиляции.']},
                    {'id': 'env_return_friend',
                     'category': 'env_return',
                     'relationship_min': 15.0,
                     'priority': 3.0,
                     'cooldown_secs': 60.0,
                     'lines': ['О, живой! А я тут без тебя скучал, {user}.',
                               'Ну наконец-то, {user}! Я уже думал, ты ушёл насовсем.']},
                    {'id': 'env_long_work_care',
                     'category': 'env_long_work',
                     'relationship_min': 10.0,
                     'priority': 2.0,
                     'cooldown_secs': 90.0,
                     'lines': ['Ты вообще собираешься отдыхать, {user}? Может, перерывчик?',
                               'Я уже устал просто смотреть. Может, отдохнём?']}]},
        "environment": {'category_interest': {'development': 1.25,
                                'browser': 1.0,
                                'communication': 1.15,
                                'gaming': 1.4,
                                'media': 1.15,
                                'office': 1.0,
                                'file_manager': 0.75,
                                'creative': 1.2,
                                'education': 1.05,
                                'system': 0.7,
                                'unknown': 0.85},
          'comment_chance_multiplier': 1.0,
          'window_interaction_interest': 1.0,
          'window_animations': {'sit': 'sit', 'lie': 'lying', 'peek': 'interacting', 'observe': 'idle'}},
        "phrases": {
            "env_development": ["О, опять программируем? Надеюсь, сегодня без ошибок компиляции.", "Ну что, коллега, работаем?", "{name} рядом, если что... вдруг ошибка выскочит."],
            "env_gaming": ["Опа, а это уже интересно!", "Может, и мне попробовать?", "Ты же говорил, что сегодня работаешь..."],
            "env_communication": ["О, с кем это мы переписываемся?", "Не отвлекаю? А то я тоже хочу внимания."],
            "env_media": ["Кино без меня? Ну ладно, я тоже посмотрю.", "Хороший звук. А перекусить не хочешь?"],
            "env_office": ["Документы, документы... Может, перерывчик?", "Я бы на твоём месте уже поставил таймер."],
            "env_creative": ["Творим? Дай посмотреть, что там получается.", "Ух ты, креативно!"],
            "env_education": ["Учимся чему-то новому? Уважаю.", "Может, потом меня чему-нибудь научишь?"],
            "env_browsing": ["Снова вкладки? Их уже целая куча.", "Что-то ищем в интернете?"],
            "env_system": ["Копаемся в настройках? Осторожнее там.", "Системные дела... звучит серьёзно."],
            "env_switch": ["Так, куда мы прыгаем? Туда-сюда, туда-сюда...", "Ты определись уже, а я понаблюдаю."],
            "env_long_work": ["Ты вообще собираешься отдыхать?", "Может, перерывчик?", "Я уже устал просто смотреть."],
            "env_return": ["О, живой!", "Ну наконец-то!", "А я тут без тебя скучал."],
            "env_idle": ["Ты тут? А то я уже..."],
            "env_away": ["Куда же ты? Ладно, подожду."],
            "env_generic": ["Что-то происходит... Я наблюдаю.", "Хм, интересно."],
            "initiative_greeting": ["{user}, привет! Это снова {name}.", "О, {user}! А {name} уже тут как тут."],
            "initiative_request": ["{user}, {name} скучает... уделишь минутку?", "Эй, {user}, посмотри на меня!"],
            "initiative_observation": ["{name} тут наблюдает: сейчас {time_of_day}, настроение — {mood}.", "Кстати, {user}, {name} всё помнит: {memory}"],
            "initiative_play": ["{user}, давай поиграем? {name} готов!", "Скучно! {user}, может, поиграем?"],
            "greeting": ["О, здорово, братишка!", "Кент на связи. Наливай!", "Чё как, командир?"],
            "talk": [
                "Да нормально всё, живём потихоньку.",
                "Вчера такое было — не поверишь!",
                "Работа? Не, не слышал.",
                "Хорошо сидим!",
                "Ты мне лучше налей, а поговорим потом.",
            ],
            "pet": ["Хе-хе, щекотно!", "Ладно, ладно, я не против.", "Эх, хорошо-то как...", "Ты настоящий друг!"],
            "feed": ["О, бутербродик! Уважаю.", "Спасибо, братишка, подкрепился.", "Вот это по-нашему!"],
            "thanks_drink": ["Ух, хорошо пошло!", "Вот это жизнь!", "Спасибо, братишка!"],
            "thanks_vodka": ["Ухх! Горькая, но наша!", "Вот теперь я ожил!", "Хороша!"],
            "thanks_soda": ["Освежился, спасибо!", "Сладенько — то что надо."],
            "thanks_water": ["Водичка — это святое.", "Освежился, спасибо!"],
            "begging": [
                "Братишка, налей немного...",
                "Слышь, у тебя стаканчика не найдётся?",
                "Ну дай глоточек, а?",
                "Есть чё пожевать? А выпить?",
            ],
            "begging_hungry": ["Братишка, я есть хочу...", "Может, покормишь, а?", "Живот к спине прилип."],
            "beg_ignored": ["Эх, никто меня не любит...", "Ну и ладно, сам справлюсь.", "Чёрствые вы все."],
            "hungry": ["Что-то жрать охота...", "Живот урчит, слышишь?"],
            "very_hungry": ["Всё, я голодный как волк!", "Еды! Срочно еды!"],
            "thirsty": ["Пить хочется...", "Во рту пересохло."],
            "very_thirsty": ["Воды... или пива!", "Сейчас в обморок упаду от жажды."],
            "tired": ["Устал что-то...", "Глаза слипаются."],
            "exhausted": ["Всё, вырубаюсь...", "Нет больше сил, братишка."],
            "displeased": ["Ну и денёк...", "Что-то ты зачастил с работой.", "Хм."],
            "irritated": ["Ты меня уже достал!", "Сколько можно работать?!", "Всё бесит!"],
            "very_irritated": ["ВСЁ! Я больше не могу!", "Ща как устрою погром!", "Ты напрашиваешься!"],
            "calm": ["Так, вроде отпустило.", "Ладно, мир-дружба.", "Успокоился маленько."],
            "angry": ["Ах ты ж!", "Ну всё, держись!", "ЫЫЫ!"],
            "break_offers": [
                "Братишка, может, перерывчик?",
                "Слушай, давай отдохнём минутку?",
                "Может, хватит на сегодня? Перерывчик!",
                "Пора бы и дух перевести.",
            ],
            "break_accepted": ["Ура, перерывчик!", "Вот и славно, отдохнём!", "Наконец-то!"],
            "break_ignored": ["Ну и работай дальше...", "Ладно, как хочешь."],
            "refuse_work": [
                "Не хочу работать!",
                "Я устал, давай потом.",
                "Работа не волк? Вот и пусть бегает.",
                "Я вчера работал. Или позавчера.",
            ],
            "work": ["Ладно, попробую поработать.", "Сейчас как возьмусь за дело!", "Работаем, братишка."],
            "wants_work": ["Так, кажется, я готов поработать.", "Есть настроение потрудиться!"],
            "idle_mutter": ["Эх, благодать...", "Хорошо сидим.", "Где бы подзаправиться?", "Красота вокруг..."],
            "tipsy": ["А хорошо пошло!", "Ик... я в порядке!", "Мир прекрасен!"],
            "drunk": ["Братишка, ты мне брат! ...ты кто?", "Ик! Ещё по одной?", "А кто это тут у нас такой красивый?"],
            "prank_icons": ["А пусть тут будут другие значки!", "Смотри, что я умею!"],
            "prank_bottles": ["Хоп!", "А ну-ка, бутылочки, попляшите!"],
            "prank_lie": ["Устал... полежу.", "Всё, я на диване. То есть на полу."],
            "prank_litter": ["Ой, бумажка...", "Не, это не мусор, это творчество!"],
        },
        "panel": {
            "needs": ["satiety", "hydration", "energy", "irritation", "work_desire", "alcohol"],
            "show_total_drinks": True,
            "drinks_label": "Выпито алкоголя",
        },
        "items": items,
        "sounds": {
            "gulp": {"file": "sounds/gulp.wav", "volume": 0.8},
            "clink": {"file": "sounds/clink.wav", "volume": 0.55},
            "trash": {"file": "sounds/trash.wav", "volume": 0.7},
        },
    }


def main():
    ensure_dirs()
    # Kent animation sheets (128x128 chibi frames from companion_art)
    sheets = ca.build_kent_game_sheets()
    for name, (img, _fps) in sheets.items():
        img.save(os.path.join(PACK, "sprites", "kent", f"{name}.png"))

    # Item sprites
    item_sprites = {
        "beer": pa.make_bottle("beer"),
        "vodka": pa.make_bottle("vodka"),
        "cola": pa.make_bottle("cola"),
        "water": pa.make_bottle("water"),
        "empty_bottle_beer": pa.make_bottle("beer", True),
        "empty_bottle_vodka": pa.make_bottle("vodka", True),
        "empty_bottle_cola": pa.make_bottle("cola", True),
        "empty_bottle_water": pa.make_bottle("water", True),
        "crumpled_paper": pa.make_crumpled_paper(),
    }
    for name, canvas in item_sprites.items():
        canvas.to_image().save(os.path.join(PACK, "sprites", "items", f"{name}.png"))

    # UI sprites
    pa.make_trash_bin().to_image().save(os.path.join(PACK, "ui", "bin.png"))
    pa.make_fake_folder().to_image().save(os.path.join(PACK, "ui", "fake_folder.png"))
    pa.make_fake_txt().to_image().save(os.path.join(PACK, "ui", "fake_txt.png"))
    pa.make_fake_app().to_image().save(os.path.join(PACK, "ui", "fake_app.png"))
    pa.make_fake_trash().to_image().save(os.path.join(PACK, "ui", "fake_trash.png"))
    ca.tray_icon().save(os.path.join(PACK, "ui", "tray_icon.png"))

    # Sounds
    gen_sounds()

    # JSON configs
    items = items_config()["items"]
    with open(os.path.join(PACK, "manifest.json"), "w", encoding="utf-8") as f:
        json.dump(manifest_config(), f, ensure_ascii=False, indent=2)
    with open(os.path.join(PACK, "character.json"), "w", encoding="utf-8") as f:
        json.dump(character_config(items), f, ensure_ascii=False, indent=2)
    with open(os.path.join(PACK, "config", "items.json"), "w", encoding="utf-8") as f:
        json.dump(items_config(), f, ensure_ascii=False, indent=2)
    print("pack written to", PACK)


if __name__ == "__main__":
    main()
