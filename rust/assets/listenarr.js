// Small helpers. Every page works without them.
'use strict'

// Dates in the time of the reader
const showTimes = (part) => {
  for (const time of part.querySelectorAll('time[datetime]')) {
    const at = new Date(time.dateTime)
    if (!Number.isNaN(at.getTime())) {
      time.textContent = at.toLocaleString([], { dateStyle: 'medium', timeStyle: 'short' })
    }
  }
}
showTimes(document)

// The menu on a phone
const button = document.getElementById('menu-button')
const menu = document.getElementById('menu')
const setMenu = (open) => {
  button.setAttribute('aria-expanded', String(open))
  menu.classList.toggle('shown', open)
}
button?.addEventListener('click', () => setMenu(button.getAttribute('aria-expanded') !== 'true'))

const closeChoices = (except) => {
  for (const choices of document.querySelectorAll('details.choices[open]')) {
    if (choices !== except) choices.open = false
  }
}
document.addEventListener('click', (event) => closeChoices(event.target.closest('details.choices')))
document.addEventListener('keydown', (event) => {
  if (event.key !== 'Escape') return
  const choices = document.activeElement?.closest('details.choices[open]')
  closeChoices()
  choices?.querySelector('summary').focus()
  if (button?.getAttribute('aria-expanded') === 'true') {
    setMenu(false)
    button.focus()
  }
})

// A cover that cannot be loaded makes room for the sign behind it
document.addEventListener(
  'error',
  (event) => {
    if (event.target instanceof HTMLImageElement) event.target.remove()
  },
  true,
)

// A question before something that cannot be undone
const makeDialog = (title, fill) => {
  const dialog = document.createElement('dialog')
  const box = document.createElement('div')
  const head = document.createElement('h2')
  head.textContent = title
  head.id = 'dialog-title'
  dialog.setAttribute('aria-labelledby', head.id)
  box.append(head)
  fill(box, dialog)
  dialog.append(box)
  dialog.addEventListener('close', () => dialog.remove())
  document.body.append(dialog)
  dialog.showModal()
  return dialog
}
const makeButton = (text, kind, act) => {
  const made = document.createElement('button')
  made.type = 'button'
  made.className = `button ${kind}`.trim()
  made.textContent = text
  made.addEventListener('click', act)
  return made
}
const makeButtons = (...all) => {
  const row = document.createElement('div')
  row.className = 'buttons'
  row.append(...all)
  return row
}
document.addEventListener('click', (event) => {
  const asked = event.target.closest('button[data-ask]')
  if (!asked || asked.dataset.sure) return
  event.preventDefault()
  makeDialog('Are you sure?', (box, dialog) => {
    const text = document.createElement('p')
    text.textContent = asked.dataset.ask
    const yes = makeButton(asked.textContent.trim(), 'danger', () => {
      dialog.close()
      asked.dataset.sure = 'yes'
      asked.click()
      delete asked.dataset.sure
    })
    const no = makeButton('Cancel', '', () => dialog.close())
    no.autofocus = true
    box.append(text, makeButtons(no, yes))
  })
})

// Moving a step of a list up or down
document.addEventListener('click', (event) => {
  const move = event.target.closest('button[data-move]')
  if (!move) return
  const item = move.closest('li')
  const other = move.dataset.move === 'up' ? item.previousElementSibling : item.nextElementSibling
  if (other) {
    if (move.dataset.move === 'up') other.before(item)
    else other.after(item)
    move.focus()
  }
})

// Looking for a folder
for (const row of document.querySelectorAll('[data-browse]')) {
  const field = row.querySelector('input')
  const open = makeButton('Browse', '', () => {
    makeDialog('Choose a folder', (box, dialog) => {
      const here = document.createElement('p')
      here.setAttribute('role', 'status')
      const list = document.createElement('div')
      list.className = 'places'
      let current = ''
      const show = async (path) => {
        const answer = await fetch(`/api/v1/filesystem/browse?path=${encodeURIComponent(path)}`)
        const found = await answer.json()
        if (!answer.ok) {
          here.textContent = found.message ?? 'This folder cannot be opened.'
          return
        }
        current = found.currentPath ?? ''
        here.textContent = current || 'This computer'
        list.replaceChildren()
        const add = (name, to) => list.append(makeButton(name, '', () => show(to)))
        if (found.parentPath !== undefined && found.parentPath !== null) add('.. (one up)', found.parentPath)
        for (const item of found.items) add(item.name, item.path)
        list.querySelector('button')?.focus()
      }
      box.append(
        here,
        list,
        makeButtons(
          makeButton('Cancel', '', () => dialog.close()),
          makeButton('Use this folder', 'primary', () => {
            if (current) field.value = current
            dialog.close()
            field.focus()
          }),
        ),
      )
      show(field.value.trim()).then(() => {
        if (!current) show('')
      })
    })
  })
  row.append(open)
}

// A file that is read into a field
for (const file of document.querySelectorAll('input[type="file"][data-into]')) {
  file.addEventListener('change', async () => {
    const field = document.getElementById(file.dataset.into)
    if (file.files[0] && field) field.value = await file.files[0].text()
  })
}

// All or none of the books in a list
document.getElementById('choose-all')?.addEventListener('click', (event) => {
  const boxes = [...document.querySelectorAll('.choose input[name="id"]')]
  const all = boxes.every((box) => box.checked)
  for (const box of boxes) box.checked = !all
  event.target.textContent = all ? 'All' : 'None'
})

// Pages that change by themselves, such as the queue
const live = document.querySelector('[data-live]')
if (live && 'EventSource' in window) {
  let waits = false
  const renew = async () => {
    waits = false
    // Nothing moves away under somebody's hands.
    if (document.querySelector('dialog[open], details[open]') || live.contains(document.activeElement)) return
    const answer = await fetch(location.href, { headers: { 'X-Live': '1' } })
    if (!answer.ok || answer.redirected) return
    const page = new DOMParser().parseFromString(await answer.text(), 'text/html')
    const fresh = page.querySelector('[data-live]')
    if (!fresh) return
    live.replaceChildren(...fresh.childNodes)
    showTimes(live)
  }
  const news = new EventSource('/live')
  news.addEventListener('message', () => {
    if (!waits) {
      waits = true
      setTimeout(renew, 1000)
    }
  })
}
