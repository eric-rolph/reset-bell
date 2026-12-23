// Finds something on screen by its text and clicks it with the mouse, like a user would.
//   osascript -l JavaScript click.js menu             lists Reset Bell's menu
//   osascript -l JavaScript click.js menu "Check now" clicks an item in it
//   osascript -l JavaScript click.js submenu "Notify me about" "$PWD/submenu.png"
//                                                     opens a submenu, takes a picture and lists it
//   osascript -l JavaScript click.js banner "Test:" "$PWD/banner.png"
//                                                     takes a picture, then clicks this notification
ObjC.import('CoreGraphics')

// Elements are looked up again on every use and may be gone by then, so keep the place instead.
const placeOf = element => [...element.position(), ...element.size()]

function point([x, y, width, height], events) {
  const place = $.CGPointMake(x + width / 2, y + height / 2)
  for (const type of events) {
    $.CGEventPost($.kCGHIDEventTap, $.CGEventCreateMouseEvent($(), type, place, $.kCGMouseButtonLeft))
    delay(0.2)
  }
}
const click = place => point(place, [$.kCGEventMouseMoved, $.kCGEventLeftMouseDown, $.kCGEventLeftMouseUp])

const attempt = (get, otherwise) => {
  try { return get() ?? otherwise } catch { return otherwise }
}

function menu(system, wanted, picture, isSubmenu) {
  const app = system.processes.whose({ bundleIdentifier: 'io.github.eric-rolph.reset-bell' })[0]
  let icon
  // macOS sometimes needs a moment to answer right after a menu has closed.
  for (let i = 0; !icon && i < 10; i++) {
    if (i) delay(0.5)
    icon = attempt(() => app.menuBars().flatMap(bar => bar.menuBarItems())[0])
  }
  if (!icon) throw new Error(attempt(() => app.exists(), false) ? 'no icon in the menu bar' : 'the app is gone')
  click(placeOf(icon))
  delay(1)
  const items = icon.menus[0].menuItems()
  const describe = item => {
    const mark = attempt(() => item.attributes.byName('AXMenuItemMarkChar').value(), '')
    return `${mark ? '[x]' : '[ ]'} ${attempt(() => item.name(), '') || '---'}`
  }
  const lines = items.map(describe)
  const found = items.find((_, i) => wanted && lines[i].slice(4) === wanted)
  if (found && isSubmenu) {
    point(placeOf(found), [$.kCGEventMouseMoved])
    delay(1.5)
    screenshot(picture)
    // Its lines can be read even when it is closed.
    if (openMenus() < 2) throw new Error('the menu has closed by itself')
    const inside = found.menus[0].menuItems().map(describe)
    // The first one closes the submenu.
    for (let i = 0; i < 2; i++) {
      system.keyCode(53) // Escape
      delay(0.5)
    }
    return inside.join('\n')
  }
  if (found) click(placeOf(found))
  else system.keyCode(53) // Escape
  if (wanted && !found) throw new Error(`no "${wanted}" in:\n${lines.join('\n')}`)
  delay(0.5)
  return lines.join('\n')
}

function openMenus() {
  const onScreen = ObjC.deepUnwrap(ObjC.castRefToObject($.CGWindowListCopyWindowInfo($.kCGWindowListOptionOnScreenOnly, 0)))
  const isMenu = window => window.kCGWindowOwnerName === 'Reset Bell' && window.kCGWindowLayer === $.CGWindowLevelForKey($.kCGPopUpMenuWindowLevelKey)
  return onScreen.filter(isMenu).length
}

function screenshot(file) {
  const shell = Application.currentApplication()
  shell.includeStandardAdditions = true
  shell.doShellScript(`screencapture -x '${file}' || true`)
}

function banner(system, wanted, picture) {
  let texts
  const search = element => {
    for (const child of attempt(() => element.uiElements(), [])) {
      const found = search(child)
      if (found) return found
    }
    const own = ['name', 'description', 'value'].map(key => attempt(() => String(element[key]()), ''))
    texts.push(own.join(' '))
    return own.some(text => text.includes(wanted)) ? element : undefined
  }
  const center = system.processes.whose({ bundleIdentifier: 'com.apple.notificationcenterui' })[0]
  // The desktop's widgets belong to the same program. Searching them can take longer than a banner stays.
  const banners = () => attempt(() => center.windows(), []).filter(w => attempt(() => w.name()) === 'Notification Center')
  const start = Date.now()
  const seconds = () => ((Date.now() - start) / 1000).toFixed(1)
  while (Date.now() - start < 15000) {
    texts = []
    const found = banners().map(search).find(element => element)
    const foundAfter = seconds()
    // A banner slides in and leaves again after five seconds. Searching takes a good part of that, so
    // from here on only its place is read. If that fails, the banners have moved: search again.
    let place = found && attempt(() => placeOf(found))
    for (let last; place && String(place) !== String(last); ) {
      last = place
      delay(0.4)
      place = attempt(() => placeOf(found))
    }
    if (place) {
      if (picture) screenshot(picture)
      click(place)
      return `clicked "${wanted}" at ${place}, found after ${foundAfter} s, clicked after ${seconds()} s`
    }
    delay(0.2)
  }
  throw new Error(`no notification with "${wanted}" in:\n${texts.join('\n')}`)
}

function run([where, text, picture]) {
  const system = Application('System Events')
  return where === 'banner' ? banner(system, text, picture) : menu(system, text, picture, where === 'submenu')
}
