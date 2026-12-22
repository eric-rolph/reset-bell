// Finds something on screen by its text and clicks it with the mouse, like a user would.
//   osascript -l JavaScript click.js menu             lists Reset Bell's menu
//   osascript -l JavaScript click.js menu "Check now" clicks an item in it
//   osascript -l JavaScript click.js banner "Test:" "$PWD/banner.png"
//                                                     takes a picture, then clicks this notification
ObjC.import('CoreGraphics')

// Elements are looked up again on every use and may be gone by then, so keep the place instead.
const placeOf = element => [...element.position(), ...element.size()]

function click([x, y, width, height]) {
  const point = $.CGPointMake(x + width / 2, y + height / 2)
  for (const type of [$.kCGEventMouseMoved, $.kCGEventLeftMouseDown, $.kCGEventLeftMouseUp]) {
    $.CGEventPost($.kCGHIDEventTap, $.CGEventCreateMouseEvent($(), type, point, $.kCGMouseButtonLeft))
    delay(0.2)
  }
}

const attempt = (get, otherwise) => {
  try { return get() ?? otherwise } catch { return otherwise }
}

function menu(system, wanted) {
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
  const lines = items.map(item => {
    const mark = attempt(() => item.attributes.byName('AXMenuItemMarkChar').value(), '')
    return `${mark ? '[x]' : '[ ]'} ${attempt(() => item.name(), '') || '---'}`
  })
  const found = items.find((_, i) => wanted && lines[i].slice(4) === wanted)
  if (found) click(placeOf(found))
  else system.keyCode(53) // Escape
  if (wanted && !found) throw new Error(`no "${wanted}" in:\n${lines.join('\n')}`)
  delay(0.5)
  return lines.join('\n')
}

function banner(system, wanted, picture) {
  let texts
  const search = element => {
    for (const child of attempt(() => element.uiElements(), [])) {
      const place = search(child)
      if (place) return place
    }
    const own = ['name', 'description', 'value'].map(key => attempt(() => String(element[key]()), ''))
    texts.push(own.join(' '))
    return own.some(text => text.includes(wanted)) ? attempt(() => placeOf(element)) : undefined
  }
  const center = system.processes.whose({ bundleIdentifier: 'com.apple.notificationcenterui' })[0]
  const shell = Application.currentApplication()
  shell.includeStandardAdditions = true
  let last
  for (let i = 0; i < 30; i++) {
    texts = []
    const place = attempt(() => center.windows(), []).map(search).find(found => found)
    // It slides in, so wait until it stands still.
    if (place && String(place) === String(last)) {
      delay(1) // it is still fading in, and does not take clicks before that
      if (picture) shell.doShellScript(`screencapture -x '${picture}'`)
      click(place)
      return `clicked "${wanted}" at ${place}`
    }
    last = place
    delay(0.2)
  }
  throw new Error(`no notification with "${wanted}" in:\n${texts.join('\n')}`)
}

function run([where, text, picture]) {
  const system = Application('System Events')
  return where === 'menu' ? menu(system, text) : banner(system, text, picture)
}
