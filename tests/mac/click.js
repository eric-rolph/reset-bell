// Finds something on screen by its text and clicks it with the mouse, like a user would.
//   osascript -l JavaScript click.js menu             lists Reset Bell's menu
//   osascript -l JavaScript click.js menu "Check now" clicks an item in it
//   osascript -l JavaScript click.js banner "Test:"   clicks the notification with this text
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
  const icon = app.menuBars().flatMap(bar => bar.menuBarItems())[0]
  if (!icon) throw new Error('no icon in the menu bar')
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
  return lines.join('\n')
}

function banner(system, wanted) {
  const texts = []
  const search = element => {
    const own = ['name', 'description', 'value'].map(key => attempt(() => String(element[key]()), ''))
    texts.push(own.join(' '))
    if (own.some(text => text.includes(wanted))) return element
    for (const child of attempt(() => element.uiElements(), [])) {
      const found = search(child)
      if (found) return found
    }
  }
  const center = system.processes.whose({ bundleIdentifier: 'com.apple.notificationcenterui' })[0]
  for (const window of center.windows()) {
    const found = search(window)
    if (found) {
      click(found)
      return `clicked "${wanted}"`
    }
  }
  throw new Error(`no notification with "${wanted}" in:\n${texts.join('\n')}`)
}

function run([where, text]) {
  const system = Application('System Events')
  return where === 'menu' ? menu(system, text) : banner(system, text)
}
