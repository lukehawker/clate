---
title: Edge cases for the parser and writer
tags:
  - not-an-item
---

# Edge cases

Prose with a list-like thing in the middle: - not an item.

## Lists

- Café über status:: fertig ✅ owner:: Zoë
-   Extra spaces after the bullet   status::   doing   
	- Tab-indented child status:: todo
- [ ] status:: todo
- [x]
- Uses std::vector and C++ lang:: cpp
- Ends with an empty value owner::
- Duplicate keys k:: 1 k:: 2
+ Plus bullet ~~strikethrough~~ text
10. Big number status:: done
- Parent
  - Child status:: todo
    - Grandchild priority:: low
  continuation line for the parent
- Hard line break at the end  

* * *

## Code

~~~
- inside tildes status:: fake
```
- still inside
~~~

````text
```
- inside a longer fence
```
````

    - indented four spaces after a blank line

#Not a heading
- under the code section

## Trailing

Last line has trailing spaces and the file ends with one newline.   
