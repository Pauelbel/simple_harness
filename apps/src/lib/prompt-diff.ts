// Keep the common word boundaries visible around the proposed replacement.
export function promptDiff(original:string, proposal:string) {
  const words=(value:string)=>value.match(/\s+|[\p{L}\p{M}\p{N}_]+|[^\s]/gu) ?? []
  const before=words(original), after=words(proposal)
  const limit=Math.min(before.length,after.length)
  let start=0,end=0
  while(start<limit && before[start]===after[start])start++
  while(end<limit-start && before[before.length-1-end]===after[after.length-1-end])end++
  return {
    prefix:before.slice(0,start).join(''),
    removed:before.slice(start,before.length-end).join(''),
    added:after.slice(start,after.length-end).join(''),
    suffix:before.slice(before.length-end).join(''),
  }
}
