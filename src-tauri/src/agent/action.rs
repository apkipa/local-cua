// Copyright (c) 2025 Bytedance Ltd. and/or its affiliates
// SPDX-License-Identifier: Apache-2.0

#[derive(Debug, Clone)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

#[derive(Debug, Clone)]
pub enum Direction {
    Down,
    Up,
    Right,
    Left,
}

#[derive(Debug, Clone)]
pub struct ClickAction {
    pub point: Point,
}

#[derive(Debug, Clone)]
pub struct LeftDoubleAction {
    pub point: Point,
}

#[derive(Debug, Clone)]
pub struct RightSingleAction {
    pub point: Point,
}

#[derive(Debug, Clone)]
pub struct DragAction {
    pub start_point: Point,
    pub end_point: Point,
}

#[derive(Debug, Clone)]
pub struct HotkeyAction {
    pub key: String,
}

#[derive(Debug, Clone)]
pub struct TypeAction {
    pub content: String,
}

#[derive(Debug, Clone)]
pub struct ScrollAction {
    pub point: Point,
    pub direction: Direction,
}

#[derive(Debug, Clone)]
pub struct WaitAction {}

#[derive(Debug, Clone)]
pub struct FinishedAction {
    pub content: String,
}

#[derive(Debug, Clone)]
pub struct LongPressAction {
    pub point: Point,
}

#[derive(Debug, Clone)]
pub struct OpenAppAction {
    pub app_name: String,
}

#[derive(Debug, Clone)]
pub struct PressHomeAction {}

#[derive(Debug, Clone)]
pub struct PressBackAction {}

#[derive(Debug, Clone)]
pub enum AgentAction {
    Click(ClickAction),
    LeftDouble(LeftDoubleAction),
    RightSingle(RightSingleAction),
    Drag(DragAction),
    Hotkey(HotkeyAction),
    Type(TypeAction),
    Scroll(ScrollAction),
    Wait(WaitAction),
    Finished(FinishedAction),
    LongPress(LongPressAction),
    OpenApp(OpenAppAction),
    PressHome(PressHomeAction),
    PressBack(PressBackAction),
}
