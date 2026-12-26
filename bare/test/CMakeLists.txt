# The test program, with the emulator from the folder VAMIGA (its Core). A game with orders of its own names its source with LOOK.
cmake_minimum_required(VERSION 3.16)
project(look CXX)
set(CMAKE_BUILD_TYPE Release)
if(NOT LOOK) # not a cache variable: that would hide the one of the game
  set(LOOK ${CMAKE_CURRENT_SOURCE_DIR}/look.cpp)
endif()
add_subdirectory(${VAMIGA}/Core core EXCLUDE_FROM_ALL)
add_executable(look ${LOOK})
target_include_directories(look PRIVATE ${CMAKE_CURRENT_SOURCE_DIR})
set_target_properties(look PROPERTIES CXX_STANDARD 20)
target_link_libraries(look VACore)
