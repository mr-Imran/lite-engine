//! Tells screen readers and other programs what is in a window that draws itself. Windows calls that
//! UI Automation.
//!
//! The window hands over a list of its controls after they have changed, and gets a message when
//! somebody uses one of them from outside. As long as nobody asks, none of this is made.

// The names of Windows, which are used as patterns here.
#![allow(non_upper_case_globals)]

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use windows::core::{implement, IUnknown, IUnknownImpl, Interface, Result, BOOL, BSTR, PCWSTR};
use windows::Win32::Foundation::{E_FAIL, E_INVALIDARG, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::Com::SAFEARRAY;
use windows::Win32::System::Ole::{SafeArrayCreateVector, SafeArrayPutElement};
use windows::Win32::System::Variant::{VARIANT, VT_I4};
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, SetForegroundWindow};

/// What a control is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Button,
    /// Its value is `on` or `off`.
    Switch,
    Slider,
    Field,
    Choice,
    Tab,
    Item,
    Link,
    Text,
}

impl Role {
    fn kind(self) -> UIA_CONTROLTYPE_ID {
        match self {
            Self::Button => UIA_ButtonControlTypeId,
            Self::Switch => UIA_CheckBoxControlTypeId,
            Self::Slider => UIA_SliderControlTypeId,
            Self::Field => UIA_EditControlTypeId,
            Self::Choice => UIA_RadioButtonControlTypeId,
            Self::Tab => UIA_TabItemControlTypeId,
            Self::Item => UIA_ListItemControlTypeId,
            Self::Link => UIA_HyperlinkControlTypeId,
            Self::Text => UIA_TextControlTypeId,
        }
    }

    fn is_chosen_from_several(self) -> bool {
        matches!(self, Self::Choice | Self::Tab | Self::Item)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    /// Stays the same for as long as it is the same control.
    pub id: i32,
    /// Left, top, width and height in pixels of the window.
    pub area: [f32; 4],
    pub role: Role,
    pub name: String,
    pub value: String,
    pub chosen: bool,
    pub focus: bool,
}

/// What somebody wants to do with a control.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wish {
    Press,
    Focus,
}

impl Wish {
    /// What the message of the window says.
    pub fn read(l: LPARAM) -> Self {
        if l.0 == 0 { Self::Press } else { Self::Focus }
    }
}

struct Tree {
    window: isize,
    message: u32,
    asked: AtomicBool,
    name: String,
    nodes: Mutex<Vec<Node>>,
}

impl Tree {
    fn nodes(&self) -> MutexGuard<'_, Vec<Node>> {
        self.nodes.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn window(&self) -> HWND {
        HWND(self.window as *mut _)
    }

    fn node(&self, id: i32) -> Result<Node> {
        // It may be gone since the question was asked.
        self.nodes().iter().find(|node| node.id == id).cloned().ok_or_else(|| windows::core::Error::from(UIA_E_ELEMENTNOTAVAILABLE_CODE))
    }

    fn wish(&self, id: i32, wish: Wish) -> Result<()> {
        unsafe { PostMessageW(Some(self.window()), self.message, WPARAM(id as u32 as usize), LPARAM(if wish == Wish::Press { 0 } else { 1 })) }
    }
}

const UIA_E_ELEMENTNOTAVAILABLE_CODE: windows::core::HRESULT = windows::core::HRESULT(UIA_E_ELEMENTNOTAVAILABLE as i32);

/// The controls of one window.
pub struct Access {
    tree: Arc<Tree>,
    root: IRawElementProviderSimple,
}

impl Access {
    /// `message` comes to the window with the number of a control and a [`Wish`].
    pub fn new(window: HWND, message: u32, name: &str) -> Self {
        let tree = Arc::new(Tree { window: window.0 as isize, message, asked: AtomicBool::new(false), name: name.into(), nodes: Mutex::default() });
        Self { root: Root(tree.clone()).into(), tree }
    }

    /// Whether anybody wants to know what is in the window.
    pub fn is_asked(&self) -> bool {
        self.tree.asked.load(Ordering::Acquire)
    }

    /// The controls from the first to the last one.
    pub fn set(&self, nodes: Vec<Node>) {
        let before = std::mem::replace(&mut *self.tree.nodes(), nodes);
        let focus = |nodes: &[Node]| nodes.iter().find(|node| node.focus).map(|node| node.id);
        let (old, new, same) = {
            let nodes = self.tree.nodes();
            (focus(&before), focus(&nodes), before.len() == nodes.len() && before.iter().zip(nodes.iter()).all(|(one, other)| one.id == other.id))
        };
        unsafe {
            if let Some(id) = new.filter(|_| new != old) {
                let _ = UiaRaiseAutomationEvent(&part(&self.tree, id), UIA_AutomationFocusChangedEventId);
            }
            if !same {
                let _ = UiaRaiseStructureChangedEvent(&self.root, StructureChangeType_ChildrenInvalidated, std::ptr::null_mut(), 0);
            }
        }
    }

    /// Reads something out that has changed without the user, such as a warning.
    pub fn say(&self, text: &str) {
        if self.is_asked() {
            let _ = unsafe { UiaRaiseNotificationEvent(&self.root, NotificationKind_Other, NotificationProcessing_MostRecent, &BSTR::from(text), &BSTR::from("lite-engine")) };
        }
    }

    /// The answer to `WM_GETOBJECT`, if it is about this.
    pub fn answer(&self, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        if l.0 as i32 != UiaRootObjectId {
            return None;
        }
        self.tree.asked.store(true, Ordering::Release);
        Some(unsafe { UiaReturnRawElementProvider(self.tree.window(), w, l, &self.root) })
    }
}

impl Drop for Access {
    fn drop(&mut self) {
        if self.is_asked() {
            unsafe {
                let _ = UiaDisconnectProvider(&self.root);
                UiaReturnRawElementProvider(self.tree.window(), WPARAM(0), LPARAM(0), None);
            }
        }
    }
}

fn part(tree: &Arc<Tree>, id: i32) -> IRawElementProviderSimple {
    Part { tree: tree.clone(), id }.into()
}

/// The window as a whole.
#[implement(IRawElementProviderSimple, IRawElementProviderFragment, IRawElementProviderFragmentRoot)]
struct Root(Arc<Tree>);

fn nothing<T: Interface>() -> Result<T> {
    // No error, but no answer either.
    Err(windows::core::Error::empty())
}

impl IRawElementProviderSimple_Impl for Root_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        Ok(ProviderOptions_ServerSideProvider)
    }

    fn GetPatternProvider(&self, _: UIA_PATTERN_ID) -> Result<IUnknown> {
        nothing()
    }

    fn GetPropertyValue(&self, property: UIA_PROPERTY_ID) -> Result<VARIANT> {
        Ok(match property {
            UIA_NamePropertyId => VARIANT::from(BSTR::from(&self.0.name)),
            UIA_ControlTypePropertyId => VARIANT::from(UIA_PaneControlTypeId.0),
            UIA_IsControlElementPropertyId | UIA_IsContentElementPropertyId => VARIANT::from(true),
            _ => VARIANT::default(),
        })
    }

    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        unsafe { UiaHostProviderFromHwnd(self.0.window()) }
    }
}

impl IRawElementProviderFragment_Impl for Root_Impl {
    fn Navigate(&self, direction: NavigateDirection) -> Result<IRawElementProviderFragment> {
        let nodes = self.0.nodes();
        let node = match direction {
            NavigateDirection_FirstChild => nodes.first(),
            NavigateDirection_LastChild => nodes.last(),
            _ => None,
        };
        node.map_or_else(nothing, |node| part(&self.0, node.id).cast())
    }

    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        Ok(std::ptr::null_mut())
    }

    fn BoundingRectangle(&self) -> Result<UiaRect> {
        // Windows knows where the window is.
        Ok(UiaRect::default())
    }

    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
        Ok(std::ptr::null_mut())
    }

    fn SetFocus(&self) -> Result<()> {
        let _ = unsafe { SetForegroundWindow(self.0.window()) };
        Ok(())
    }

    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        Ok(self.to_interface())
    }
}

/// The corner of the window on the screen.
fn corner(window: HWND) -> (f64, f64) {
    let mut point = POINT::default();
    let _ = unsafe { ClientToScreen(window, &mut point) };
    (f64::from(point.x), f64::from(point.y))
}

impl IRawElementProviderFragmentRoot_Impl for Root_Impl {
    fn ElementProviderFromPoint(&self, x: f64, y: f64) -> Result<IRawElementProviderFragment> {
        let from = corner(self.0.window());
        let (x, y) = ((x - from.0) as f32, (y - from.1) as f32);
        let nodes = self.0.nodes();
        // What was drawn last lies on top.
        let there = nodes.iter().rev().find(|node| {
            let [left, top, wide, high] = node.area;
            x >= left && x < left + wide && y >= top && y < top + high
        });
        there.map_or_else(|| Ok(self.to_interface()), |node| part(&self.0, node.id).cast())
    }

    fn GetFocus(&self) -> Result<IRawElementProviderFragment> {
        let nodes = self.0.nodes();
        nodes.iter().find(|node| node.focus).map_or_else(nothing, |node| part(&self.0, node.id).cast())
    }
}

/// One control. It asks the list every time, since the window goes on changing.
#[implement(IRawElementProviderSimple, IRawElementProviderFragment, IInvokeProvider, IToggleProvider, IValueProvider, ISelectionItemProvider)]
struct Part {
    tree: Arc<Tree>,
    id: i32,
}

impl IRawElementProviderSimple_Impl for Part_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        Ok(ProviderOptions_ServerSideProvider)
    }

    fn GetPatternProvider(&self, pattern: UIA_PATTERN_ID) -> Result<IUnknown> {
        let node = self.tree.node(self.id)?;
        let has = match pattern {
            UIA_InvokePatternId => matches!(node.role, Role::Button | Role::Link | Role::Item),
            UIA_TogglePatternId => node.role == Role::Switch,
            UIA_SelectionItemPatternId => node.role.is_chosen_from_several(),
            UIA_ValuePatternId => !node.value.is_empty() && node.role != Role::Switch,
            _ => false,
        };
        if has { Ok(self.to_interface()) } else { nothing() }
    }

    fn GetPropertyValue(&self, property: UIA_PROPERTY_ID) -> Result<VARIANT> {
        let node = self.tree.node(self.id)?;
        Ok(match property {
            UIA_NamePropertyId => VARIANT::from(BSTR::from(&node.name)),
            UIA_ControlTypePropertyId => VARIANT::from(node.role.kind().0),
            UIA_IsEnabledPropertyId | UIA_IsControlElementPropertyId | UIA_IsContentElementPropertyId => VARIANT::from(true),
            UIA_IsKeyboardFocusablePropertyId => VARIANT::from(node.role != Role::Text),
            UIA_HasKeyboardFocusPropertyId => VARIANT::from(node.focus),
            _ => VARIANT::default(),
        })
    }

    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        nothing()
    }
}

impl IRawElementProviderFragment_Impl for Part_Impl {
    fn Navigate(&self, direction: NavigateDirection) -> Result<IRawElementProviderFragment> {
        if direction == NavigateDirection_Parent {
            return Ok(Root(self.tree.clone()).into());
        }
        let nodes = self.tree.nodes();
        let at = nodes.iter().position(|node| node.id == self.id);
        let beside = match direction {
            NavigateDirection_NextSibling => at.and_then(|at| nodes.get(at + 1)),
            NavigateDirection_PreviousSibling => at.and_then(|at| nodes.get(at.checked_sub(1)?)),
            _ => None,
        };
        beside.map_or_else(nothing, |node| part(&self.tree, node.id).cast())
    }

    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        unsafe {
            let list = SafeArrayCreateVector(VT_I4, 0, 2);
            if list.is_null() {
                return Err(E_FAIL.into());
            }
            for (index, number) in [UiaAppendRuntimeId as i32, self.id].iter().enumerate() {
                SafeArrayPutElement(list, &(index as i32), std::ptr::from_ref(number).cast())?;
            }
            Ok(list)
        }
    }

    fn BoundingRectangle(&self) -> Result<UiaRect> {
        let from = corner(self.tree.window());
        let [x, y, wide, high] = self.tree.node(self.id)?.area.map(f64::from);
        Ok(UiaRect { left: from.0 + x, top: from.1 + y, width: wide, height: high })
    }

    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
        Ok(std::ptr::null_mut())
    }

    fn SetFocus(&self) -> Result<()> {
        let _ = unsafe { SetForegroundWindow(self.tree.window()) };
        self.tree.wish(self.id, Wish::Focus)
    }

    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        Ok(Root(self.tree.clone()).into())
    }
}

impl IInvokeProvider_Impl for Part_Impl {
    fn Invoke(&self) -> Result<()> {
        self.tree.wish(self.id, Wish::Press)
    }
}

impl IToggleProvider_Impl for Part_Impl {
    fn Toggle(&self) -> Result<()> {
        self.tree.wish(self.id, Wish::Press)
    }

    fn ToggleState(&self) -> Result<ToggleState> {
        Ok(if self.tree.node(self.id)?.value == "on" { ToggleState_On } else { ToggleState_Off })
    }
}

impl IValueProvider_Impl for Part_Impl {
    fn SetValue(&self, _: &PCWSTR) -> Result<()> {
        Err(E_INVALIDARG.into())
    }

    fn Value(&self) -> Result<BSTR> {
        Ok(BSTR::from(self.tree.node(self.id)?.value))
    }

    fn IsReadOnly(&self) -> Result<BOOL> {
        Ok(true.into())
    }
}

impl ISelectionItemProvider_Impl for Part_Impl {
    fn Select(&self) -> Result<()> {
        self.tree.wish(self.id, Wish::Press)
    }

    fn AddToSelection(&self) -> Result<()> {
        self.Select()
    }

    fn RemoveFromSelection(&self) -> Result<()> {
        Err(E_INVALIDARG.into())
    }

    fn IsSelected(&self) -> Result<BOOL> {
        Ok(self.tree.node(self.id)?.chosen.into())
    }

    fn SelectionContainer(&self) -> Result<IRawElementProviderSimple> {
        Ok(Root(self.tree.clone()).into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree() -> Arc<Tree> {
        let node = |id, role, name: &str, value: &str| Node { id, area: [id as f32 * 10.0, 0.0, 10.0, 10.0], role, name: name.into(), value: value.into(), chosen: id == 2, focus: id == 3 };
        let nodes = vec![node(1, Role::Button, "Settings", ""), node(2, Role::Tab, "CPU", "17 %"), node(3, Role::Switch, "Moving", "on")];
        Arc::new(Tree { window: 0, message: 0, asked: AtomicBool::new(false), name: "Panel".into(), nodes: Mutex::new(nodes) })
    }

    #[test]
    fn one_can_go_through_all_controls_and_back() {
        let root: IRawElementProviderFragment = Root(tree()).into();
        unsafe {
            let name = |part: &IRawElementProviderFragment| part.cast::<IRawElementProviderSimple>().unwrap().GetPropertyValue(UIA_NamePropertyId).unwrap().to_string();
            let first = root.Navigate(NavigateDirection_FirstChild).unwrap();
            let second = first.Navigate(NavigateDirection_NextSibling).unwrap();
            let third = second.Navigate(NavigateDirection_NextSibling).unwrap();
            assert_eq!([name(&first), name(&second), name(&third)], ["Settings", "CPU", "Moving"]);
            assert!(third.Navigate(NavigateDirection_NextSibling).is_err(), "there are no more");
            assert_eq!(name(&third.Navigate(NavigateDirection_PreviousSibling).unwrap()), "CPU");
            assert_eq!(name(&second.Navigate(NavigateDirection_Parent).unwrap()), "Panel");
        }
    }

    #[test]
    fn every_control_can_only_do_what_it_is_for() {
        let tree = tree();
        unsafe {
            let can = |id, pattern| part(&tree, id).GetPatternProvider(pattern).is_ok();
            assert!(can(1, UIA_InvokePatternId) && !can(1, UIA_TogglePatternId) && !can(1, UIA_ValuePatternId));
            assert!(can(2, UIA_SelectionItemPatternId) && can(2, UIA_ValuePatternId) && !can(2, UIA_InvokePatternId));
            assert!(can(3, UIA_TogglePatternId));
            assert_eq!(part(&tree, 3).cast::<IToggleProvider>().unwrap().ToggleState().unwrap(), ToggleState_On);
            assert!(part(&tree, 2).cast::<ISelectionItemProvider>().unwrap().IsSelected().unwrap().as_bool());
            assert!(part(&tree, 9).GetPropertyValue(UIA_NamePropertyId).is_err(), "it is gone");
        }
    }

    #[test]
    fn the_control_with_the_focus_and_the_one_under_a_point_are_found() {
        let root: IRawElementProviderFragmentRoot = Root(tree()).into();
        unsafe {
            let id = |part: IRawElementProviderFragment| part.cast::<IRawElementProviderSimple>().unwrap().GetPropertyValue(UIA_NamePropertyId).unwrap().to_string();
            assert_eq!(id(root.GetFocus().unwrap()), "Moving");
            assert_eq!(id(root.ElementProviderFromPoint(25.0, 5.0).unwrap()), "CPU");
            assert_eq!(id(root.ElementProviderFromPoint(500.0, 5.0).unwrap()), "Panel");
        }
    }
}
