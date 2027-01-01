// Small helpers. Every page works without them.
'use strict'

// Dates in the time of the reader
for (const time of document.querySelectorAll('time[datetime]')) {
  const at = new Date(time.dateTime)
  if (!Number.isNaN(at.getTime())) {
    time.textContent = at.toLocaleString([], { dateStyle: 'medium', timeStyle: 'short' })
  }
}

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
