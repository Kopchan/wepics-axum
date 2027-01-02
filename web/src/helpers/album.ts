import type { Ref } from 'vue'
import type { SortType } from '@/api'
import { mediaSortTypes } from '@/api'

export const reverseCheckInSortType = (
  refPiniaSortType: Ref<SortType | null | undefined>,
  refIsReveres: Ref<boolean>,
  refSort: Ref<string>,
): boolean => {
  if (refPiniaSortType.value != null)
    return refPiniaSortType.value.reverse !== refIsReveres.value
  else {
    const sortType = mediaSortTypes.find(s => s.value === refSort.value)
    if (!sortType) return refIsReveres.value
    return sortType?.reverse !== refIsReveres.value
  }
}
