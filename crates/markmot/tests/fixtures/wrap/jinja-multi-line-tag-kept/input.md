A paragraph whose prose runs on before a tag that spans
several lines {{ table(
    'harbours',   columns=['name', 'quay'],
) }} and then
more prose after   it, filled again on its own up to the hundredth column as any paragraph is.

{{ include_table(
  'boats') }}
* a list item right under the tag keeps its place, no blank line added
