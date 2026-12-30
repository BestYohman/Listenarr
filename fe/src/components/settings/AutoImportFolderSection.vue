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
    title="Automatic Import Folder"
    intro="Put a book in this folder and Listenarr does the rest: it finds the book on Audible, adds it to your library, names the files and moves them into place. It checks every minute and waits until a book has been complete for 2 minutes. When it isn't sure which book it is, it asks you here."
    save-label="Save automatic import folder"
    test-id="auto-import-folder"
    :folder="importFolder"
    @choose="choosing = $event"
  >
    <FolderField
      id="auto-import-folder"
      v-model="folder"
      label="Folder to import from"
      help="Any folder this computer can open, apart from your library and the watched downloads folder. Leave it empty to turn this off."
      :disabled="!importFolder.loaded.value"
    />

    <FormRow
      label="Put new books in"
      label-for="auto-import-library"
      help="The library folder new books go to. A book you already have in Listenarr without files keeps its own place."
    >
      <select id="auto-import-library" v-model="library" :disabled="!importFolder.loaded.value">
        <option value="">Default library folder{{ defaultPath }}</option>
        <option v-for="root in roots" :key="root.id" :value="root.path">
          {{ root.name }} ({{ root.path }})
        </option>
      </select>
    </FormRow>

    <FormRow
      label="Delete originals after import"
      label-for="auto-import-delete"
      help="Deletes a book from this folder once every audio file in it is in your library. When this is off, a copy stays here."
    >
      <input
        id="auto-import-delete"
        v-model="deleteImported"
        :disabled="!importFolder.loaded.value"
        type="checkbox"
      />
    </FormRow>
  </ImportFolderPanel>

  <LibraryImportSearchModal
    v-if="choosing"
    :item="itemToMatch(choosing)"
    @close="choosing = null"
    @select="choose"
  />
</template>

<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import LibraryImportSearchModal from '@/components/domain/audiobook/LibraryImportSearchModal.vue'
import FolderField from '@/components/settings/FolderField.vue'
import FormRow from '@/components/settings/FormRow.vue'
import ImportFolderPanel from '@/components/settings/ImportFolderPanel.vue'
import { serverMessage, useImportFolder } from '@/composables/useImportFolder'
import { apiService } from '@/services/api'
import type { LibraryImportItem } from '@/stores/libraryImport'
import type { RootFolder, SearchResult, WatchedFolderItem } from '@/types'

const folder = ref('')
const library = ref('')
const deleteImported = ref(true)
const roots = ref<RootFolder[]>([])
const choosing = ref<WatchedFolderItem | null>(null)

const importFolder = useImportFolder({
  folderKey: 'autoImportFolder',
  loadReport: () => apiService.getAutoImportReport(),
  show: (settings) => {
    folder.value = settings.autoImportFolder ?? ''
    library.value = settings.autoImportLibrary ?? ''
    deleteImported.value = settings.deleteImportedFromAutoImportFolder ?? true
  },
  read: () => ({
    autoImportFolder: folder.value.trim(),
    autoImportLibrary: library.value,
    deleteImportedFromAutoImportFolder: deleteImported.value,
  }),
})

const defaultPath = computed(() => {
  const root = roots.value.find(({ isDefault }) => isDefault)
  return root ? ` (${root.path})` : ''
})

onMounted(async () => {
  try {
    roots.value = await apiService.getRootFolders()
  } catch {
    // The default folder can still be used
  }
})

/** The Find Match window works on a row of Library Import; only its names matter here. */
function itemToMatch(item: WatchedFolderItem): LibraryImportItem {
  return {
    id: item.chooseId ?? item.name,
    fullPath: item.name,
    sourceFiles: [],
    folderPath: '',
    relativePath: item.name,
    folderName: item.name,
    detectedTitle: item.title ?? undefined,
    detectedAuthor: item.author ?? undefined,
    format: '',
    fileCount: 0,
    selectedMatch: null,
    hasSearched: true,
    isSearching: false,
    selected: false,
  }
}

async function choose(result: SearchResult) {
  const id = choosing.value?.chooseId
  if (!id) return
  try {
    await apiService.chooseAutoImportBook(id, result.asin ?? '', result.region)
    importFolder.report(`${result.title} will be imported at the next check, within 2 minutes.`)
  } catch (error) {
    importFolder.report(serverMessage(error, 'That did not work. Try again.'), true)
  }
}
</script>

<style scoped>
input[type='checkbox'] {
  width: 1.25rem;
  height: 1.25rem;
  accent-color: var(--brand-500);
}

select {
  width: 100%;
  padding: 0.9rem 0.85rem;
  border: 1px solid #444;
  border-radius: 6px;
  background-color: #202020;
  color: #fff;
  font-size: 0.95rem;
  font-family: inherit;
}

select:focus {
  outline: none;
  border-color: var(--brand-500);
  box-shadow: 0 0 0 3px rgba(77, 171, 247, 0.1);
}
</style>
