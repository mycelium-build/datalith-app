Note title: {{ note.title }}
{% for entry in note.metadata %}{{ entry.0 }}: {{ entry.1 }}
{% endfor %}
{% for line in note.lines %}{{ line }}
{% endfor %}