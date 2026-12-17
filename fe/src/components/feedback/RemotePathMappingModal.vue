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
  <Modal :visible="visible" size="md" @close="closeModal">
    <template #header>
      <ModalHeader
        :title="(editingMapping ? 'Edit' : 'Add') + ' Remote Path Mapping'"
        :icon="PhLink"
        @close="closeModal"
      />
    </template>

    <template #default>
      <ModalForm @submit="handleSubmit">
        <ModalBody>
          <h3 class="modal-section-title"><PhLink /> Configuration</h3>

          <!-- Use modal body styling for these fields rather than the FormSection card -->
          <div class="modal-section-body">
            <div class="section-card">
              <FormField
                id="mapping-name"
                label="Mapping Name"
                help="Friendly name to identify this mapping"
              >
                <input
                  id="mapping-name"
                  v-model="formData.name"
                  type="text"
                  placeholder="Friendly name for this mapping"
                  class="form-control"
                />
              </FormField>

              <FormField id="download-client" label="Download Client">
                <select
                  id="download-client"
                  v-model="formData.downloadClientId"
                  class="form-control"
                  required
                >
                  <option v-for="c in downloadClients" :key="c.id" :value="c.id">
                    {{ c.name }}
                  </option>
                </select>
              </FormField>

              <FormField
                id="remote-path"
                label="Remote Path"
                help="Path as seen by the download client (in its Docker container or remote system)"
                required
              >
                <div class="input-with-icon">
                  <input
                    id="remote-path"
                    v-model="formData.remotePath"
                    type="text"
                    placeholder="/path/to/complete/downloads"
                    class="form-control"
                    required
                  />
                </div>
              </FormField>

              <FormField
                id="local-path"
                label="Local Path"
                help="Path as seen by Listenarr (on this system where Listenarr is running)"
                :error="localPathError"
                required
              >
                <FolderBrowser
                  v-model="formData.localPath"
                  input-id="local-path"
                  :inline="true"
                  @open-modal="showBrowser = true"
                />
                <FolderBrowserModal
                  v-model:visible="showBrowser"
                  v-model:modelValue="formData.localPath"
                  :show-input="true"
                  :show-files="false"
                  @close="showBrowser = false"
                />
              </FormField>
            </div>
          </div>
        </ModalBody>
      </ModalForm>
    </template>

    <template #footer>
      <ModalFooter :showCancel="false">
        <template #left>
          <button class="cancel-button btn" @click="closeModal()"><PhX /> Cancel</button>
        </template>
        <template #default>
          <button type="submit" form="modal-form" class="btn btn-primary"><PhCheck /> Save</button>
        </template>
      </ModalFooter>
    </template>
  </Modal>
</template>

<script setup lang="ts">
import { ref, watch } from 'vue'
import { PhX, PhCheck, PhLink } from '@phosphor-icons/vue'
import { Modal, ModalHeader, ModalFooter, ModalForm, ModalBody } from '@/components/feedback'
import { FormField } from '@/components/base'
import FolderBrowser from '@/components/ui/FolderBrowser.vue'
import FolderBrowserModal from '@/components/feedback/FolderBrowserModal.vue'
import type { DownloadClientConfiguration, RemotePathMapping } from '@/types'

interface Props {
  visible: boolean
  editingMapping: RemotePathMapping | null
  downloadClients: DownloadClientConfiguration[]
}

interface Emits {
  (e: 'close'): void
  (e: 'save', mapping: Omit<RemotePathMapping, 'id' | 'createdAt' | 'updatedAt'>): void
}

const props = defineProps<Props>()
const emit = defineEmits<Emits>()

const formData = ref({
  name: '',
  downloadClientId: '',
  remotePath: '',
  localPath: '',
})

const showBrowser = ref(false)
const localPathError = ref('')

// Fill the form each time it opens, so a new mapping does not start with what was entered before
watch(
  [() => props.editingMapping, () => props.visible],
  ([newMapping]) => {
    localPathError.value = ''
    if (newMapping) {
      formData.value = {
        name: newMapping.name || '',
        downloadClientId: newMapping.downloadClientId || '',
        remotePath: newMapping.remotePath || '',
        localPath: newMapping.localPath || '',
      }
    } else {
      // Reset form for new mapping
      formData.value = {
        name: '',
        downloadClientId: '',
        remotePath: '',
        localPath: '',
      }
    }
  },
  { immediate: true },
)

watch(
  () => formData.value.localPath,
  () => (localPathError.value = ''),
)

const handleSubmit = () => {
  if (!formData.value.localPath?.trim()) {
    localPathError.value = 'Enter or choose the folder where Listenarr finds these downloads.'
    return
  }
  emit('save', formData.value)
}

const closeModal = () => {
  emit('close')
}
</script>
