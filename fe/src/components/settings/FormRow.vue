<!--
  Listenarr - Audiobook Management System
  Copyright (C) 2024-2026 Listenarr Contributors

  This program is free software: you can redistribute it and/or modify
  it under the terms of the GNU Affero General Public License as published
  by the Free Software Foundation, either version 3 of the License, or
  (at your option) any later version.

  This program is distributed in the hope that it will be useful,
  but WITHOUT ANY WARRANTY; without even the implied warranty of
  MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE. See the
  GNU Affero General Public License for more details.

  You should have received a copy of the GNU Affero General Public License
  along with this program. If not, see <https://www.gnu.org/licenses/>.
-->
<template>
  <div class="form-group">
    <label v-if="label" :for="fieldId" class="form-row-label">{{ label }}</label>
    <div ref="control" class="form-row-control">
      <slot />
    </div>
    <span v-if="help" :id="helpId" class="form-help">{{ help }}</span>
  </div>
</template>

<script setup lang="ts">
import { computed, onMounted, onUpdated, ref } from 'vue'

const props = defineProps<{ label?: string; help?: string; labelFor?: string }>()
const control = ref<HTMLElement | null>(null)
const ownId = `form-row-${Math.random().toString(36).slice(2, 9)}`
const foundId = ref<string>()
const fieldId = computed(() => props.labelFor ?? foundId.value)
const helpId = computed(() => `${props.labelFor ?? ownId}-help`)

// The field comes in through a slot, so its label and help text are tied to it here. Without this a
// screen reader announces neither.
const describeField = () => {
  const fields = Array.from(control.value?.querySelectorAll('input, select, textarea') ?? [])
  const field = props.labelFor
    ? fields.find((element) => element.id === props.labelFor)
    : fields.length === 1
      ? fields[0]
      : undefined
  if (!field) return
  if (!props.labelFor) {
    if (!field.id) field.id = ownId
    foundId.value = field.id
  }
  if (props.help && !field.hasAttribute('aria-describedby')) {
    field.setAttribute('aria-describedby', helpId.value)
  }
}

onMounted(describeField)
onUpdated(describeField)
</script>

<style scoped>
.form-row-label {
  display: block;
  margin-bottom: 0.5rem;
  font-weight: 500;
  color: #fff;
}
.form-row-control {
  display: block;
}
.form-help {
  display: block;
  margin-top: 0.5rem;
  font-size: 0.85rem;
  color: #adb5bd;
  line-height: 1.5;
}
</style>
