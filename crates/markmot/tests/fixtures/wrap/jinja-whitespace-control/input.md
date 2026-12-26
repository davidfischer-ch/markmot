Some prose
{%- if draft -%}
 that reads on,  {{- status -}} then more, the tag a word whatever the whitespace control around it says.
{%- endif %}

{% for boat in boats -%}
* {{ boat.name }}
{% endfor %}

{% if wide %}
* first item
* second item
{% endif %}
