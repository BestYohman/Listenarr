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
  <ImportFolderPanel
    title="Watched Downloads Folder"
    intro="For books you download yourself. Listenarr checks this folder every 2 minutes. A finished book that matches one you are missing is imported like any other download. Everything else is left alone."
    save-label="Save watched folder"
    test-id="watched-folder"
    :folder="importFolder"
  >
    <FolderField
      id="watched-folder"
      v-model="folder"
      label="Folder to watch"
      help="Any folder this computer can open. Leave it empty to turn this off."
      :disabled="!importFolder.loaded.value"
    />

    <FormRow
      label="Delete downloads after import"
      label-for="watched-folder-delete"
      help="Deletes a book from this folder once every audio file in it is in your library. Leave this off if torrents you added yourself seed from here."
    >
      <input
        id="watched-folder-delete"
        v-model="deleteImported"
        :disabled="!importFolder.loaded.value"
        type="checkbox"
      />
    </FormRow>
  </ImportFolderPanel>
</template>

<script setup lang="ts">
import { ref } from 'vue'
import FolderField from '@/components/settings/FolderField.vue'
import FormRow from '@/components/settings/FormRow.vue'
import ImportFolderPanel from '@/components/settings/ImportFolderPanel.vue'
import { useImportFolder } from '@/composables/useImportFolder'
import { apiService } from '@/services/api'

const folder = ref('')
const deleteImported = ref(false)

const importFolder = useImportFolder({
  folderKey: 'watchedFolder',
  loadReport: () => apiService.getWatchedFolderReport(),
  show: (settings) => {
    folder.value = settings.watchedFolder ?? ''
    deleteImported.value = settings.deleteImportedFromWatchedFolder ?? false
  },
  read: () => ({
    watchedFolder: folder.value.trim(),
    deleteImportedFromWatchedFolder: deleteImported.value,
  }),
})
</script>

<style scoped>
input[type='checkbox'] {
  width: 1.25rem;
  height: 1.25rem;
  accent-color: var(--brand-500);
}
</style>
