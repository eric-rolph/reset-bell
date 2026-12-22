// Finds something on screen by its text and clicks it with the mouse, like a user would.
//   osascript -l JavaScript click.js menu             lists Reset Bell's menu
//   osascript -l JavaScript click.js menu "Check now" clicks an item in it
//   osascript -l JavaScript click.js banner "Test:" "$PWD/banner.png"
//                                                     takes a picture, then clicks this notification
ObjC.import('CoreGraphics')

function click(element) {
  const [x, y] = element.position()
  const [width, height] = element.size()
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
  click(icon)
  delay(1)
  const items = icon.menus[0].menuItems()
  const lines = items.map(item => {
    const mark = attempt(() => item.attributes.byName('AXMenuItemMarkChar').value(), '')
    return `${mark ? '[x]' : '[ ]'} ${attempt(() => item.name(), '') || '---'}`
  })
  const found = items.find((_, i) => wanted && lines[i].slice(4) === wanted)
  if (found) click(found)
  else system.keyCode(53) // Escape
  if (wanted && !found) throw new Error(`no "${wanted}" in:\n${lines.join('\n')}`)
  delay(0.5)
  return lines.join('\n')
}

function banner(system, wanted, picture) {
  let texts = []
  // The innermost element with the text, which is the banner itself or a part of it.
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
  const place = element => [...element.position(), ...element.size()].join(' ')
  for (let i = 0; i < 20; i++) {
    texts = []
    for (const window of attempt(() => center.windows(), [])) {
      const found = search(window)
      if (!found) continue
      // It slides in, so wait until it stands still.
      for (let last; last !== (last = place(found)); ) delay(0.5)
      const me = Application.currentApplication()
      me.includeStandardAdditions = true
      if (picture) me.doShellScript(`screencapture -x '${picture}'`)
      const what = `${found.role()} at ${place(found)}`
      click(found)
      return `clicked "${wanted}", ${what}`
    }
    delay(0.5)
  }
  throw new Error(`no notification with "${wanted}" in:\n${texts.join('\n')}`)
}

function run([where, text, picture]) {
  const system = Application('System Events')
  return where === 'menu' ? menu(system, text) : banner(system, text, picture)
}
