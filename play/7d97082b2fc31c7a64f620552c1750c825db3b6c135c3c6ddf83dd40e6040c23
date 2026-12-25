// The settings of the gallery. The buttons of the list have a data-locale, so
// the engine changes the language and remembers it without help from here.
fn update(state, event) {
    if "Escape" in event.input.actions { return #{state:state, scene:"menu"}; }
    #{state:state, sound:if event.phase == "enter" { "turn" } else { () }}
}
