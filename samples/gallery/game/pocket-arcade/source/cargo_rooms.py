"""Rooms of Cargo Cove, and the search that turns them into puzzles.

A room lists its walls (#), floor (-), deep water (~) and pads (.). The search
pulls the crates away from the pads and keeps the start that needs the most
pushes, so each puzzle can be solved and is as hard as its room allows. Rooms
that already have crates ($) and a fox (@) are only solved. There, a crate
pushed into a gap (w) fills it.
"""
from collections import deque

ROOMS = [
    ("First Delivery", 9, """
#######
#--#--#
#-----#
#--#..#
#-----#
#######
"""), ("Round the Post", 16, """
########
#------#
#-#-##-#
#-..---#
#-#----#
#------#
########
"""), ("Mind the Gap", 0, """
########
#@-#---#
#-$w-.-#
#-$#---#
#--#####
#--#
####
"""), ("Two Doors", 34, """
#########
#---#---#
#-#---#-#
#-#.#.#-#
#---.---#
###---###
  #####
"""), ("Broken Pier", 0, """
#########
#@--#---#
#-$$w-..#
#-$-#---#
#-$-w---#
#---#####
#####
"""), ("Cold Storage", 60, """
#########
#---#---#
#-#---#-#
#---#---#
##-...-##
#---#---#
#-#---#-#
#---#---#
#########
"""), ("The Long Quay", 44, """
##########
#----#---#
#-##---#-#
#--#..-#-#
##--..---#
 #--##-###
 #-----#
 #######
"""), ("Harbour Office", 26, """
########
#---#--#
#------#
##.##--#
#-.----#
#-.-#--#
#---#--#
########
"""), ("Night Shift", 90, """
##########
#---#----#
#--------#
#-##..##-#
#----.---#
#-#-.--#-#
#---#----#
##########
"""), ("The Last Ship", 400, """
#########
#--#----#
#----#--#
#-#...#-#
#--..---#
##-#--#-#
 #------#
 #--#####
 ####
"""),
]
WAYS = {"R": (1, 0), "L": (-1, 0), "U": (0, -1), "D": (0, 1)}


def parse(text):
    rows = text.strip("\n").split("\n")
    marks = {(c, r): mark for r, row in enumerate(rows) for c, mark in enumerate(row)}
    cells = {k for k, v in marks.items() if v in "-.$@w"}
    find = lambda mark: frozenset(k for k, v in marks.items() if v == mark)
    return rows, cells, find


def flood(cells, start):
    seen, queue = {start}, deque([start])
    while queue:
        x, y = queue.popleft()
        for a, b in WAYS.values():
            cell = (x + a, y + b)
            if cell in cells and cell not in seen:
                seen.add(cell)
                queue.append(cell)
    return seen


def walk(cells, start, end):
    """The moves of the shortest walk, or None."""
    back, queue = {start: ""}, deque([start])
    while queue:
        at = queue.popleft()
        if at == end:
            return back[at]
        for way, (a, b) in WAYS.items():
            cell = (at[0] + a, at[1] + b)
            if cell in cells and cell not in back:
                back[cell] = back[at] + way
                queue.append(cell)


def solve(cells, gaps, pads, boxes, start):
    """The solution with the fewest pushes, as a string of moves."""
    # Cells from which a crate can never reach a pad are dead.
    live, queue = set(pads), deque(pads)
    while queue:
        x, y = queue.popleft()
        for a, b in WAYS.values():
            cell = (x - a, y - b)
            if cell in cells and cell not in live and (x - 2 * a, y - 2 * b) in cells:
                live.add(cell)
                queue.append(cell)
    key = lambda man, boxes, gaps: (min(flood(cells - boxes - gaps, man)), boxes, gaps)
    begin = (start, boxes, gaps)
    seen, queue = {key(*begin)}, deque([(begin, None)])
    while queue:
        node = queue.popleft()
        (man, boxes, gaps), _ = node
        if pads <= boxes:
            moves = []
            while node[1]:
                before, push = node[1]
                (man, boxes, gaps), _ = before
                stand, way = push
                moves.append(walk(cells - boxes - gaps, man, stand) + way)
                node = before
            return "".join(reversed(moves))
        reach = flood(cells - boxes - gaps, man)
        for x, y in boxes:
            for way, (a, b) in WAYS.items():
                to = (x + a, y + b)
                if (x - a, y - b) not in reach or to not in cells or to in boxes:
                    continue
                if to in gaps:
                    state = ((x, y), boxes - {(x, y)}, gaps - {to})
                elif to in live or gaps:
                    state = ((x, y), boxes - {(x, y)} | {to}, gaps)
                else:
                    continue
                mark = key(*state)
                if mark not in seen:
                    seen.add(mark)
                    queue.append((state, (node, ((x - a, y - b), way))))


def hardest(cells, pads, pushes):
    """Pull the crates off the pads until `pushes` moves away or the farthest start."""
    # One state for each area in which the fox can stand once all is delivered.
    seen, queue = set(), deque()
    left = cells - pads
    while left:
        area = flood(cells - pads, min(left))
        left -= area
        queue.append((min(area), pads, 0))
        seen.add((min(area), pads))
    best = None
    while queue and len(seen) < 400000:
        man, boxes, depth = queue.popleft()
        if best is None or len(boxes & pads) <= len(best[1] & pads):
            best = (man, boxes, depth)
            if depth >= pushes and not boxes & pads:
                break
        reach = flood(cells - boxes, man)
        for x, y in boxes:
            for a, b in WAYS.values():
                stand, to = (x + a, y + b), (x + 2 * a, y + 2 * b)
                if stand in reach and to in cells and to not in boxes:
                    moved = boxes - {(x, y)} | {stand}
                    mark = (min(flood(cells - moved, to)), moved)
                    if mark not in seen:
                        seen.add(mark)
                        queue.append((*mark, depth + 1))
    return best


def puzzles():
    for name, pushes, text in ROOMS:
        rows, cells, find = parse(text)
        pads = find(".")
        if pushes:
            man, boxes, depth = hardest(cells, pads, pushes)
            gaps = frozenset()
        else:
            man, boxes, gaps = min(find("@")), find("$"), find("w")
        moves = solve(cells, gaps, pads, boxes, man)
        assert moves, f"{name} cannot be solved"
        yield {"name": name, "rows": rows, "cells": cells, "pads": pads, "gaps": gaps, "boxes": boxes, "start": man, "moves": moves}


if __name__ == "__main__":
    import time
    for p in puzzles():
        print(p["name"], len(p["boxes"]), "crates", len(p["moves"]), "moves", round(time.time() % 1000, 1))
